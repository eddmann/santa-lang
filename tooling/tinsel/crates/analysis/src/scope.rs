//! Lexical environments. Every closure keeps the one it was created in and
//! every branch refines its own, so copies share structure: a copy is free and
//! an insertion replaces only the path to one name in a balanced tree.
use super::*;

#[derive(Clone)]
pub(super) struct BindingInfo<'a> {
    pub value: Ty<'a>,
    pub mutable: bool,
    /// Set during the scan for later function declarations and barriers.
    pub future: Option<Rc<Future<'a>>>,
}
pub(super) struct Future<'a> {
    /// Only lambdas created directly in this Body can refer to it before then.
    pub body: usize,
    /// An ordinary declaration here blocks a lambda from looking further
    /// out for a future declaration. Direct reads still see the outer one.
    pub blocked: bool,
    /// What the name means to the rest of that Body, which is a function
    /// declared further down in an enclosing one.
    pub hidden: Option<BindingInfo<'a>>,
}
#[derive(Clone, Default)]
pub(super) struct Env<'a> {
    names: Tree<'a>,
    /// The innermost Body, unless a lambda has been entered since.
    body: Option<usize>,
    /// Enclosing Bodies whose later declarations are out of reach.
    outer: Vec<usize>,
}
impl<'a> Env<'a> {
    pub fn get(&self, name: &str) -> Option<&BindingInfo<'a>> {
        let mut found = self.names.get(name)?;
        while let Some(future) = &found.future {
            if self.body != Some(future.body) && !self.outer.contains(&future.body) {
                return (!future.blocked).then_some(found);
            }
            found = future.hidden.as_ref()?
        }
        Some(found)
    }
    pub fn insert(&mut self, name: &'a str, info: BindingInfo<'a>) {
        // A function this Body had yet to declare has a value from now on. An
        // expression can also declare its name first. Then it counts as ready
        // too early, which at worst leaves an error unreported.
        if let Some(b) = self.names.get(name) {
            let ours = |future: &Rc<Future>| Some(future.body) == self.body;
            let target = b.value.function().map(|f| &f.target);
            if let (true, Some(Target::Forward(ready))) =
                (b.future.as_ref().is_some_and(ours), target)
            {
                ready.set(true)
            }
        }
        self.names.insert(name, info)
    }
    pub fn enter(&mut self, id: usize) {
        self.outer.extend(self.body.replace(id))
    }
    pub fn capture(&self) -> Self {
        Self {
            body: None,
            ..self.clone()
        }
    }
}

/// Every environment a closure holds. Each function sees the ones before it,
/// so releasing the last would otherwise recurse through the whole program.
#[derive(Default)]
pub(super) struct Captured<'a> {
    list: Vec<Rc<Env<'a>>>,
    limit: usize,
}
impl<'a> Captured<'a> {
    pub fn keep(&mut self, env: Env<'a>) -> Rc<Env<'a>> {
        if self.list.len() >= self.limit {
            self.list.retain(|env| Rc::strong_count(env) > 1);
            self.limit = 1024.max(2 * self.list.len());
        }
        let env = Rc::new(env);
        self.list.push(env.clone());
        env
    }
}
impl Drop for Captured<'_> {
    fn drop(&mut self) {
        // Latest first, while what it refers to is still held here.
        while self.list.pop().is_some() {}
    }
}

/// A persistent treap. Ranks come from the names, so the shape is repeatable.
#[derive(Clone, Default)]
struct Tree<'a>(Option<Rc<Entry<'a>>>);
#[derive(Clone)]
struct Entry<'a> {
    name: &'a str,
    rank: u64,
    info: BindingInfo<'a>,
    left: Tree<'a>,
    right: Tree<'a>,
}
impl<'a> Tree<'a> {
    fn get(&self, name: &str) -> Option<&BindingInfo<'a>> {
        let mut tree = self;
        while let Some(e) = &tree.0 {
            tree = match name.cmp(e.name) {
                Ordering::Equal => return Some(&e.info),
                Ordering::Less => &e.left,
                Ordering::Greater => &e.right,
            }
        }
        None
    }
    fn rank(&self) -> u64 {
        self.0.as_ref().map_or(0, |e| e.rank)
    }
    fn insert(&mut self, name: &'a str, info: BindingInfo<'a>) {
        let Some(e) = self.0.as_mut().map(Rc::make_mut) else {
            let mut hash = DefaultHasher::new();
            name.hash(&mut hash);
            self.0 = Some(Rc::new(Entry {
                name,
                rank: hash.finish(),
                info,
                left: Self::default(),
                right: Self::default(),
            }));
            return;
        };
        // Insert below, then rotate a higher ranked child up.
        let mut child = match name.cmp(e.name) {
            Ordering::Equal => {
                e.info = info;
                return;
            }
            Ordering::Less => {
                e.left.insert(name, info);
                if e.left.rank() <= e.rank {
                    return;
                }
                let mut child = std::mem::take(&mut e.left);
                e.left = std::mem::take(&mut child.entry().right);
                child
            }
            Ordering::Greater => {
                e.right.insert(name, info);
                if e.right.rank() <= e.rank {
                    return;
                }
                let mut child = std::mem::take(&mut e.right);
                e.right = std::mem::take(&mut child.entry().left);
                child
            }
        };
        let below = std::mem::take(self);
        if name < below.0.as_ref().unwrap().name {
            child.entry().right = below
        } else {
            child.entry().left = below
        }
        *self = child;
    }
    fn entry(&mut self) -> &mut Entry<'a> {
        Rc::make_mut(self.0.as_mut().unwrap())
    }
}
