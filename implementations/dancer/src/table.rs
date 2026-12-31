//! The storage of a Set or a Dictionary. A trie finds an entry and a vector
//! keeps the order of insertion. Every step costs about the logarithm of the
//! size, and a copy shares everything until one of the two changes.
use super::{
    items::Items,
    value::{discard, Value, Value::*},
    *,
};
use im_rc::{HashMap, Vector};
use num_traits::ToPrimitive;

#[derive(Clone, Default)]
pub struct Table {
    // An entry removed from the middle leaves a hole, so the others keep their
    // places. The first and the last slot are never holes.
    order: Vector<Value>,
    holes: usize,
    // The place of the first slot. Removing it moves no other place.
    start: usize,
    data: HashMap<Value, Entry>,
    base: Option<Box<Packed>>,
}
#[derive(Clone)]
struct Entry {
    // Nil in a Set.
    value: Value,
    place: usize,
}
// A completed numeric loop may publish a compact base. Future edits still
// use the persistent hash trie, including stored nil values and mixed keys.
#[derive(Clone)]
struct Packed {
    cells: Rc<Vec<i32>>,
    removed: im_rc::HashSet<usize>,
}
pub(crate) const EMPTY: i32 = i32::MIN;
/// The place of an entry that replaces one of the packed base.
const UNKNOWN: usize = usize::MAX;
/// No Decimal of a program is a NaN.
const HOLE: Value = Dec(f64::NAN);
fn is_hole(x: &Value) -> bool {
    matches!(x, Dec(d) if d.is_nan())
}

impl Packed {
    fn get(&self, key: &Value) -> Option<i32> {
        let Int(n) = key else { return None };
        let i = n.to_usize()?;
        let x = *self.cells.get(i)?;
        (x != EMPTY && !self.removed.contains(&i)).then_some(x)
    }
}
impl Table {
    pub(crate) fn packed(keys: Vec<u32>, cells: Vec<i32>) -> Self {
        let mut table = Self::default();
        table.order = keys.into_iter().map(|i| Int(i.into())).collect();
        table.base = Some(Box::new(Packed {
            cells: Rc::new(cells),
            removed: Default::default(),
        }));
        table
    }
    fn packed_value(&self, key: &Value) -> Option<i32> {
        self.base.as_ref()?.get(key)
    }
    pub fn len(&self) -> usize {
        self.order.len() - self.holes
    }
    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }
    /// The value of a key, unless only the packed base holds it.
    pub(crate) fn stored(&self, key: &Value) -> Option<&Value> {
        self.data.get(key).map(|entry| &entry.value)
    }
    pub fn get(&self, key: &Value) -> Option<Value> {
        self.stored(key)
            .cloned()
            .or_else(|| self.packed_value(key).map(|v| Int(v.into())))
    }
    pub fn contains(&self, key: &Value) -> bool {
        self.data.contains_key(key) || self.packed_value(key).is_some()
    }
    /// Every value outside the packed base, which holds only numbers.
    pub(crate) fn values(&self) -> impl Iterator<Item = &Value> {
        self.data.values().map(|entry| &entry.value)
    }
    /// The keys in order.
    pub fn iter(&self) -> impl Iterator<Item = &Value> {
        self.order.iter().filter(|x| !is_hole(x))
    }
    pub fn first(&self) -> Option<&Value> {
        self.order.front()
    }
    pub fn last(&self) -> Option<&Value> {
        self.order.back()
    }
    /// The first key from a slot on. Moves the slot behind it.
    pub(crate) fn step(&self, slot: &mut usize) -> Option<&Value> {
        loop {
            let key = self.order.get(*slot)?;
            *slot += 1;
            if !is_hole(key) {
                return Some(key);
            }
        }
    }
    pub(crate) fn keys(&self) -> Items {
        Items::General(if self.holes == 0 {
            self.order.clone()
        } else {
            self.iter().cloned().collect()
        })
    }
    pub fn insert(&mut self, key: Value, value: Value) {
        if let Some(entry) = self.data.get_mut(&key) {
            entry.value = value;
            return;
        }
        let place = if self.packed_value(&key).is_some() {
            UNKNOWN
        } else {
            self.order.push_back(key.clone());
            self.start + self.order.len() - 1
        };
        self.data.insert(key, Entry { value, place });
    }
    pub fn remove(&mut self, key: &Value) {
        let slot = match self.data.get(key) {
            Some(entry) if entry.place != UNKNOWN => entry.place - self.start,
            None if self.packed_value(key).is_none() => return,
            _ => self.order.iter().position(|x| x == key).unwrap(),
        };
        self.vacate(slot, key);
    }
    pub fn remove_first(&mut self) {
        if let Some(key) = self.first().cloned() {
            self.vacate(0, &key);
        }
    }
    fn vacate(&mut self, slot: usize, key: &Value) {
        self.data.remove(key);
        if let (Some(base), Int(i)) = (&mut self.base, key) {
            if let Some(i) = i.to_usize().filter(|i| *i < base.cells.len()) {
                base.removed.insert(i);
            }
        }
        if slot == 0 {
            self.order.pop_front();
            self.start += 1;
        } else if slot + 1 == self.order.len() {
            self.order.pop_back();
        } else {
            self.order[slot] = HOLE;
            self.holes += 1;
        }
        while self.order.front().is_some_and(is_hole) {
            self.order.pop_front();
            self.start += 1;
            self.holes -= 1;
        }
        while self.order.back().is_some_and(is_hole) {
            self.order.pop_back();
            self.holes -= 1;
        }
        // Each removal has paid for one of the holes that this closes.
        if self.holes > 64 + self.len() {
            self.order = self.iter().cloned().collect();
            self.holes = 0;
            self.start = 0;
            for (place, key) in self.order.iter().enumerate() {
                if let Some(entry) = self.data.get_mut(key) {
                    entry.place = place;
                }
            }
        }
    }
    /// What remains of a Set without the members of another.
    pub fn without(&self, other: &Self) -> Self {
        let mut rest = Self::default();
        // Taking many out one by one costs more than collecting the others.
        if other.len() < self.len() / 3 {
            rest = self.clone();
            for key in other.iter().filter(|key| self.contains(key)) {
                rest.remove(key);
            }
        } else {
            for key in self.iter().filter(|key| !other.contains(key)) {
                rest.insert(key.clone(), Nil);
            }
        }
        rest
    }
}
impl Drop for Table {
    fn drop(&mut self) {
        if !self.data.is_empty() {
            discard(std::mem::take(&mut self.data), |data| {
                let mut node = Self::default();
                node.data = data;
                Dict(Rc::new(node))
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Against a plain list of pairs, with old versions kept alive so that a
    // shared trie or vector cannot change under them.
    #[test]
    fn edits_match_a_list_of_pairs() {
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut random = move |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        let key = |k: usize| match k % 5 {
            0 => Value::list([Int(k.into()), Nil]),
            _ => Int(k.into()),
        };
        let numbers = |n: usize| (0..n).map(|i| (Int(i.into()), Int(i.into()))).collect();
        let packed = Table::packed((0..500).collect(), (0..500).collect());
        let mut versions: Vec<(Table, Vec<(Value, Value)>)> =
            vec![(Table::default(), vec![]), (packed, numbers(500))];
        for round in 0..400 {
            let (mut table, mut model) = versions[random(versions.len())].clone();
            // Some rounds mostly grow, some mostly shrink.
            let grows = random(10);
            for _ in 0..random(300) {
                if random(10) < grows {
                    let (k, v) = (key(random(900)), Int(round.into()));
                    table.insert(k.clone(), v.clone());
                    match model.iter_mut().find(|e| e.0 == k) {
                        Some(e) => e.1 = v,
                        None => model.push((k, v)),
                    }
                } else if random(4) == 0 {
                    table.remove_first();
                    if !model.is_empty() {
                        model.remove(0);
                    }
                } else {
                    // Present, absent or the last.
                    let i = random(model.len() + 2);
                    let k = model.get(i).or(model.last()).map(|e| e.0.clone());
                    let k = k.unwrap_or(Nil);
                    table.remove(&k);
                    model.retain(|e| e.0 != k);
                }
            }
            let (other, removed) = &versions[random(versions.len())];
            if random(3) == 0 {
                // Only a Set can lose the members of another table.
                let mut set = Table::default();
                table.iter().for_each(|k| set.insert(k.clone(), Nil));
                table = set.without(other);
                model.retain(|e| removed.iter().all(|r| r.0 != e.0));
                model.iter_mut().for_each(|e| e.1 = Nil);
            }
            versions.push((table, model));
            if versions.len() > 40 {
                versions.remove(2 + random(20));
            }
            for (table, model) in &versions {
                assert_eq!(table.len(), model.len());
                assert_eq!(table.is_empty(), model.is_empty());
                assert_eq!(table.first(), model.first().map(|e| &e.0));
                assert_eq!(table.last(), model.last().map(|e| &e.0));
                assert!(table.iter().eq(model.iter().map(|e| &e.0)));
                assert!(table.keys().iter().eq(table.iter()));
                assert!(model.iter().all(|(k, v)| table.get(k).as_ref() == Some(v)));
                assert!((0..20).all(|k| {
                    let k = key(k);
                    table.contains(&k) == model.iter().any(|e| e.0 == k)
                }));
                assert!(table.order.len() <= 64 + 2 * table.len());
                let mut slot = 0;
                assert!(model.iter().all(|e| table.step(&mut slot) == Some(&e.0)));
                assert_eq!(table.step(&mut slot), None);
            }
        }
    }
}
