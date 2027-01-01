//! The native ABI. Frame-owned registers hold persistent values. Scope exits
//! restore mappings, leaving shared locations and escaping closures intact.
use super::*;
use pattern::{Bindings, Mode, Probe};
use V::*;

// The first handles are ABI constants, never entries in the register file.
// This lets a function take ownership of its argument vector as-is.
const FIRST: usize = 5;
fn integer_word(w: usize) -> Option<i64> {
    (w >> 63 != 0).then_some(((w << 1) as i64) >> 1)
}

#[derive(Default)]
struct Body {
    descriptor: Option<usize>,
    item: usize,
    registers: usize,
    probes: usize,
    reserved: HashMap<usize, (Slot, bool)>,
}
struct Reservation {
    name: String,
    slot: Slot,
    captured: bool,
}
pub struct Frame<'a> {
    pub ctx: &'a mut Context,
    module: Rc<Module>,
    function: usize,
    pub env: Env,
    forward: Env,
    pub(super) slots: Option<Rc<[Option<Slot>]>>,
    body: Body,
    // A pattern scope adds names without opening a new lexical Body.
    scopes: Vec<(Env, Option<Body>)>,
    reservation: Option<Reservation>,
    origin: Site,
    regs: Vec<V>,
    pinned: usize,
    induction: Option<usize>,
    // Inclusive endpoint and last committed iteration for direct each.
    // Ordinary calls have no induction and cannot enter the bulk path.
    endpoint: i64,
    completed: i64,
    probes: Vec<Probe>,
    abrupt: Option<Flow>,
}
impl<'a> Frame<'a> {
    pub fn new(
        ctx: &'a mut Context,
        module: Rc<Module>,
        env: Env,
        forward: Env,
        origin: Site,
    ) -> Self {
        Self {
            ctx,
            module,
            function: 0,
            env,
            forward,
            slots: None,
            body: Body::default(),
            scopes: vec![],
            origin,
            regs: vec![],
            pinned: 0,
            induction: None,
            endpoint: 0,
            completed: 0,
            probes: vec![],
            reservation: None,
            abrupt: None,
        }
    }
    pub fn run(&mut self, id: usize) -> R<V> {
        if self.ctx.row_fuel != 0 {
            self.ctx.charge(self.module.data.functions[id].row_cost)?;
        }
        self.function = id;
        let code = self.module.code[id];
        let reg = unsafe { code(self) };
        if reg == 0 {
            Err(self.abrupt.take().unwrap())
        } else {
            Ok(self.argument(reg))
        }
    }
    // Only for unary, flat callbacks with no tail transfer. A fresh logical
    // invocation can reuse capacity, but no previous temporaries or probes.
    pub fn visit_integer(&mut self, id: usize, i: &mut i64, endpoint: i64) -> R<V> {
        self.endpoint = endpoint;
        self.completed = *i;
        self.function = id;
        self.induction = Some((*i as usize) | (1 << 63));
        self.regs.clear();
        self.probes.clear();
        self.scopes.clear();
        self.body = Body::default();
        self.pinned = 0;
        let result = unsafe { (self.module.code[id])(self) };
        *i = self.completed;
        if result == 0 {
            match self.abrupt.take().unwrap() {
                Flow::Return(..) => Ok(Nil),
                other => Err(other),
            }
        } else {
            Ok(Nil)
        }
    }
    // A fixed-arity callback cannot transfer control to the trampoline.
    // Reuse only empty register capacity, never values or lexical state.
    pub fn callback<const N: usize>(&mut self, id: usize, args: [V; N]) -> R<V> {
        self.regs = std::mem::take(&mut self.ctx.registers);
        let result = (|| {
            let desc = &self.module.data.functions[id];
            if desc
                .params
                .iter()
                .all(|(p, _)| matches!(p.kind, Pat::Name(_)))
            {
                self.regs.extend(args);
            } else {
                for ((p, at), arg) in desc.params.iter().zip(args) {
                    if !pattern::bind(
                        p,
                        arg,
                        Mode::Required(&self.module.data),
                        self.ctx,
                        &mut |_, v| self.regs.push(v),
                    )
                    .map_err(|e| self.ctx.anchor(e, *at))?
                    {
                        return Err(self.ctx.anchor(Flow::Code("Pattern"), *at));
                    }
                }
            }
            self.pinned = self.regs.len();
            match self.run(id) {
                Err(Flow::Return(v, _)) => Ok(v),
                other => other,
            }
        })();
        if self.ctx.registers.capacity() < self.regs.capacity() && self.regs.capacity() <= 256 {
            self.regs.clear();
            self.ctx.registers = std::mem::take(&mut self.regs);
        }
        result
    }
    pub fn parameters(&mut self, id: usize, args: Vec<V>) -> R<()> {
        let desc = &self.module.data.functions[id];
        let mode = Mode::Required(&self.module.data);
        if desc.register_params {
            // The compiler emits one slot per bound name in pattern order.
            if desc
                .params
                .iter()
                .all(|(p, _)| matches!(p.kind, Pat::Name(_)))
            {
                self.regs = args;
            } else {
                for ((p, at), arg) in desc.params.iter().zip(args) {
                    let at = if *at == 0 { self.origin } else { *at };
                    if !pattern::bind(p, arg, mode, self.ctx, &mut |_, v| self.regs.push(v))
                        .map_err(|e| self.ctx.anchor(e, at))?
                    {
                        return Err(self.ctx.anchor(Flow::Code("Pattern"), at));
                    }
                }
            }
            self.pinned = self.regs.len();
            return Ok(());
        }
        let mut out = vec![];
        let mut values = args.into_iter();
        for (p, at) in &self.module.data.functions[id].params {
            let v = if matches!(p.kind, Pat::Rest(_)) {
                list(values.by_ref())
            } else {
                values.next().unwrap()
            };
            let at = if *at == 0 { self.origin } else { *at };
            match &p.kind {
                Pat::Name(n) | Pat::Rest(Some(n)) => {
                    out.push((n.clone(), v));
                    continue;
                }
                Pat::Wild | Pat::Rest(None) => continue,
                _ => {}
            }
            if !pattern::bind(p, v, mode, self.ctx, &mut |n, v| {
                out.push((n.to_owned(), v))
            })
            .map_err(|e| self.ctx.anchor(e, at))?
            {
                return Err(self.ctx.anchor(Flow::Code("Pattern"), at));
            }
        }
        self.install(out, false);
        Ok(())
    }
    fn install(&mut self, out: Bindings, mutable: bool) {
        for (n, v) in out {
            self.ctx.bind(&mut self.env, n, v, mutable)
        }
    }
    fn capture_value(&self, i: usize) -> Option<&V> {
        match self.captured(i).ok()? {
            Slot::Cell(id, _) => self.ctx.store.cells.get(id),
            Slot::Value(v) | Slot::Service(v) => Some(v),
        }
    }
    // A staged write carries a guarded cell id + 1. Read-only scans
    // carry a capture index, which can also name an immutable value.
    fn edit_source(&self, slot: usize, scan: usize) -> Option<&Items> {
        let source = if scan != 0 {
            self.capture_value(slot)?
        } else {
            self.ctx.store.cells.get(&(slot - 1))?
        };
        match source {
            List(xs) => Some(xs),
            _ => None,
        }
    }
    fn captured(&self, i: usize) -> R<&Slot> {
        self.slots.as_ref().unwrap()[i]
            .as_ref()
            .ok_or(Flow::Code("Name"))
    }
    fn slot(&self, name: &str) -> R<&Slot> {
        let slot = self
            .env
            .get(name)
            .or_else(|| self.forward.get(name))
            .ok_or_else(|| report::unknown(name))?;
        if let Slot::Cell(id, _) = slot {
            if !self.ctx.store.cells.contains_key(id) {
                return Err(report::uninitialized(name));
            }
        }
        Ok(slot)
    }
    /// The name behind an indexed capture.
    fn captured_name(&self, i: usize) -> &str {
        &self.module.data.functions[self.function].slots[i]
    }
    fn reserve(&mut self, i: usize, flags: usize) {
        if flags & 2 != 0 && !matches!(self.env.get("memoize"), Some(Slot::Service(_))) {
            return;
        }
        let Pat::Name(n) = &self.module.data.patterns[i].kind else {
            unreachable!()
        };
        let (slot, captured) = if flags & 8 != 0 {
            self.body.reserved[&self.body.item].clone()
        } else {
            (Slot::Cell(self.ctx.fresh(), flags & 4 != 0), false)
        };
        self.reservation = Some(Reservation {
            name: n.clone(),
            slot,
            captured,
        })
    }
    fn closure(&mut self, id: usize, kernel: Option<native::Kernel>) -> V {
        let desc = &self.module.data.functions[id];
        let mut env = HashMap::new();
        let mut forward = HashMap::new();
        // Fully indexed frames never consult named environment maps.
        // Resolve forward and self edges exactly once, keeping the location.
        let mut resolve = |n: &String| -> Option<(Slot, bool)> {
            if let Some(r) = &mut self.reservation {
                if r.name == *n {
                    r.captured = true;
                    return Some((r.slot.clone(), false));
                }
            }
            if let Some(v) = self.env.get(n) {
                return Some((v.clone(), false));
            }
            // A reservation alone never becomes visible. Search this creation
            // site before propagating the enclosing lambda's unresolved need.
            if let Some(body) = self.body.descriptor {
                if let Some(d) = self.module.data.bodies[body]
                    .iter()
                    .find(|d| d.item > self.body.item && d.names.contains(n))
                {
                    if let Some((slot, used)) = self.body.reserved.get_mut(&d.item) {
                        *used = true;
                        return Some((slot.clone(), true));
                    }
                    return None;
                }
            }
            self.forward.get(n).map(|slot| (slot.clone(), true))
        };
        let slots = if desc.indexed {
            (!desc.slots.is_empty())
                .then(|| desc.slots.iter().map(|n| resolve(n).map(|v| v.0)).collect())
        } else {
            for n in &desc.captures {
                if let Some((slot, later)) = resolve(n) {
                    let dest = if later { &mut forward } else { &mut env };
                    dest.insert(n.clone(), slot);
                }
            }
            (!desc.slots.is_empty()).then(|| {
                desc.slots
                    .iter()
                    .map(|n| env.get(n).or_else(|| forward.get(n)).cloned())
                    .collect()
            })
        };
        let share = |map: HashMap<String, Slot>| {
            if map.is_empty() {
                self.module.empty.clone()
            } else {
                Rc::new(map)
            }
        };
        let name = self.reservation.as_ref().map_or_else(
            || self.module.names[id].clone(),
            |r| Rc::from(r.name.as_str()),
        );
        let rest = matches!(desc.params.last().map(|p| &p.0.kind), Some(Pat::Rest(_)));
        let min = desc.params.len() - rest as usize;
        let origin = if self.module.data.library {
            self.origin
        } else {
            0
        };
        callable(
            min,
            if rest { usize::MAX } else { min },
            Target::Closure {
                kernel,
                module: self.module.clone(),
                id,
                slots,
                env: share(env),
                forward: share(forward),
                name,
                origin,
            },
        )
    }
    fn enter(&mut self) {
        self.scopes
            .push((self.env.clone(), Some(std::mem::take(&mut self.body))))
    }
    fn check(&mut self, pat: usize, value: V, mode: usize) -> R<bool> {
        let mut out = vec![];
        let success = pattern::bind(
            &self.module.data.patterns[pat],
            value,
            if mode == 2 {
                Mode::IfLet(&self.module.data)
            } else {
                Mode::Required(&self.module.data)
            },
            self.ctx,
            &mut |n, v| out.push((n.to_owned(), v)),
        )?;
        if success {
            if mode == 2 {
                self.scopes.push((self.env.clone(), None))
            }
            self.install(out, mode == 1)
        }
        Ok(success)
    }
    // The high bit distinguishes a two's-complement i63 from a handle.
    fn val(&self, i: usize) -> V {
        match i {
            0 => unreachable!(),
            1 => Nil,
            2 => Bool(false),
            3 => Bool(true),
            4 => Hole,
            _ if i >> 63 == 1 => int(((i << 1) as i64) >> 1),
            _ => self.regs[i - FIRST].clone(),
        }
    }
    // Truth checks borrow a value and never consume the operand. In
    // particular, testing a tagged Integer should not box it first.
    fn truth(&self, word: usize) -> bool {
        match word {
            1 | 2 => false,
            3 | 4 => true,
            w if w >> 63 != 0 => w != (1 << 63),
            _ => self.regs[word - FIRST].truth(),
        }
    }
    fn immediate(v: &V) -> Option<usize> {
        if let Int(n) = v {
            if let Some(x) = n
                .to_i64()
                .filter(|n| (-(1i64 << 62)..(1i64 << 62)).contains(n))
            {
                return Some((x as usize) | (1usize << 63));
            }
        }
        match v {
            Nil => Some(1),
            Bool(false) => Some(2),
            Bool(true) => Some(3),
            _ => None,
        }
    }
    fn reg(&mut self, v: V) -> usize {
        Self::immediate(&v).unwrap_or_else(|| {
            self.regs.push(v);
            FIRST + self.regs.len() - 1
        })
    }
    // Argument expressions finish at the call. Only pinned registers
    // can be referenced by later expressions. Move temporaries so a consumed
    // argument does not keep a collection shared until the frame returns.
    fn argument(&mut self, word: usize) -> V {
        if word >> 63 == 0 && word >= FIRST + self.pinned {
            std::mem::replace(&mut self.regs[word - FIRST], Nil)
        } else {
            self.val(word)
        }
    }
    fn short_args(&mut self, a: usize, b: usize) -> Vec<V> {
        match (a, b) {
            (0, 0) => vec![],
            (_, 0) => vec![self.argument(a)],
            _ => vec![self.argument(a), self.argument(b)],
        }
    }
    // Only a non-failing integer edit using the distributed assoc may
    // update a location directly. A shadow, partial, alias changed while
    // evaluating the arguments, or unsupported key uses normal dispatch.
    fn assoc_assign<const N: usize>(
        &mut self,
        slot: usize,
        fun: V,
        args: [V; N],
        site: Site,
    ) -> R<usize> {
        fn canonical(f: &V) -> bool {
            matches!(f,Fun(call) if matches!(&call.target,
                Target::Closure{module,name,origin:0,..} if module.specialize_library && name.as_ref()=="assoc"))
        }
        let partial = match &fun {
            Fun(f) => match &f.target {
                Target::Partial(target, slots) => Some((target, slots.as_slice())),
                _ => None,
            },
            _ => None,
        };
        let candidate = match (partial, args.as_slice()) {
            (_, [key @ Int(_), v, source]) if canonical(&fun) && !matches!(v, Hole) => {
                Some((key, v, source))
            }
            (Some((target, [key @ Int(_), v, Hole])), [source])
                if canonical(target) && !matches!(v, Hole) =>
            {
                Some((key, v, source))
            }
            _ => None,
        };
        if let Some((key, v, source)) = candidate {
            let old = &self.ctx.store.cells[&slot];
            let eligible = match (source, old) {
                (Dict(a), Dict(b)) => Rc::ptr_eq(a, b),
                (List(Items::Packed(a)), List(Items::Packed(b))) if Rc::ptr_eq(a, b) => {
                    let List(xs) = old else { unreachable!() };
                    key.int()?.to_usize().is_some_and(|i| i < xs.len())
                }
                _ => false,
            };
            if eligible {
                let (key, v) = (key.clone(), v.clone());
                drop(args);
                self.ctx.gc.write(slot);
                let cell = self.ctx.store.cells.get_mut(&slot).unwrap();
                match cell {
                    Dict(d) => Rc::make_mut(d).put(key, v),
                    List(xs) => xs.set(key.int()?.to_usize().unwrap(), v),
                    _ => unreachable!(),
                }
                let result = cell.clone();
                return Ok(self.reg(result));
            }
        }
        let result = self.ctx.apply(fun, Vec::from(args), site)?;
        self.ctx.gc.write(slot);
        self.ctx.store.cells.insert(slot, result.clone());
        Ok(self.reg(result))
    }
    /// Leave through the common unwind block.
    #[inline(always)]
    fn leave(&mut self, flow: Flow) -> R<usize> {
        self.abrupt = Some(flow);
        Ok(0)
    }
    #[cold]
    #[inline(never)]
    fn fail(&mut self, e: Flow, site: Site) -> usize {
        let e = if self.module.data.library {
            e.private()
        } else {
            e
        };
        self.abrupt = Some(self.ctx.anchor(e, site));
        0
    }
    fn args(&mut self, i: usize) -> Vec<V> {
        let List(xs) = self.argument(i) else {
            unreachable!()
        };
        xs.into_args()
    }
}

// All fallible operations cross the ABI via a zero result. Rust never throws
// through LLVM frames. The common native unwind block forwards that sentinel.
macro_rules! runtime {
    ($($op:ident($f:ident,$site:ident,$($arg:ident),+) $body:block)*)=>{
        $(
            #[no_mangle]
            #[allow(unused_variables)]
            extern "C" fn $op($f:&mut Frame<'_>,$site:Site,$($arg:usize),+)->usize{
                // Library instructions use site zero. Keep the caller that
                // forced a lazy value even when its step was created elsewhere.
                let caller=$f.ctx.caller_site;
                if $site!=0 { $f.ctx.caller_site=$site; }
                let $site=if $site==0{$f.origin}else{$site};
                let result:R<usize>=(||$body)();
                $f.ctx.caller_site=caller;
                match result{
                    Ok(r)=>r,
                    Err(e)=>$f.fail(e,$site)
                }
            }
        )*
        pub fn retain_exports(){
            $(std::hint::black_box($op as *const ());)*
            std::hint::black_box(crate::parallel::st_parallel_range as *const ());
        }
    }
}
runtime! {
    // Speculative operations return ordinary success words even on a miss.
    // The emitter branches to the original body before writing anything.
    // Locations use id+1 (1 means unavailable); values reserve 4 for failure.
    st_edit_first(f,s,a,b,c){
        Ok(f.induction.unwrap_or(4))
    }
    st_edit_last(f,s,a,b,c){
        Ok((f.endpoint as usize)|(1usize<<63))
    }
    st_edit_complete(f,s,last,slot,word){
        f.completed=last as i64;
        if slot!=0 {
            let value=f.val(word);
            *f.ctx.store.cells.get_mut(&(slot-1)).unwrap()=value;
            f.ctx.gc.write(slot-1);
        }
        Ok(1)
    }
    st_edit_length(f,s,slot,scan,c){
        Ok(f.edit_source(slot,scan).map_or(1,|xs| xs.len()+1))
    }
    // The emitted loop cannot invoke Rust, create an alias, or allocate
    // before its last pointer use. It checks every index and stored word.
    st_edit_dense(f,s,slot,scan,c){
        if scan!=0 {
            let Some(Items::Packed(p))=f.edit_source(slot,scan) else{return Ok(1)};
            return Ok(p.scan_words().map_or(1, |xs| xs.as_ptr() as usize))
        }
        let id=slot-1;
        let start=integer_word(f.induction.unwrap()).unwrap();
        let visits=start.abs_diff(f.endpoint) as usize+1;
        let Some(List(Items::Packed(p)))=f.ctx.store.cells.get_mut(&id) else{unreachable!()};
        let Some(words)=list::Pages::edit_words(p,visits) else{return Ok(1)};
        f.ctx.gc.write(id);
        Ok(words.as_mut_ptr() as usize)
    }
    st_edit_guard(f,s,xs,assoc,c){
        if f.induction.is_none(){return Ok(1)}
        if !matches!(f.capture_value(assoc).and_then(fusion::standard),Some("assoc")){return Ok(1)}
        match f.captured(xs){
            Ok(Slot::Cell(id,true)) if matches!(f.ctx.store.cells.get(id),Some(List(Items::Packed(_))))=>Ok(id+1),
            _=>Ok(1)
        }
    }
    st_edit_writable(f,s,a,b,c){
        match f.captured(a){
            Ok(Slot::Cell(id,true)) if f.ctx.store.cells.contains_key(id)=>Ok(id+1),
            _=>Ok(1)
        }
    }
    st_edit_scalar(f,s,a,b,c){
        Ok(match f.capture_value(a){
            Some(x @ (Nil|Int(_)))=>Frame::immediate(x).unwrap_or(4),
            _=>4
        })
    }
    st_edit_load(f,s,slot,key,scan){
        let Some(i)=integer_word(key) else{return Ok(4)};
        let Some(xs)=f.edit_source(slot,scan) else{return Ok(4)};
        if i as usize>=xs.len(){return Ok(4)}
        Ok(match xs.load(i as usize){
            Some(Some(n))=>(n as usize)|(1usize<<63),
            Some(None)=>1,
            None=>4
        })
    }
    st_edit_store(f,s,slot,key,value){
        let id=slot-1;
        let i=integer_word(key).unwrap() as usize;
        let x=integer_word(value);
        let List(xs)=f.ctx.store.cells.get_mut(&id).unwrap() else{unreachable!()};
        let Items::Packed(pages)=xs else{unreachable!()};
        // A wider integer may first widen a page. Subsequent stores to
        // that page then use the generic, still in-bounds write.
        if !list::Pages::store(pages,i,x){
            xs.set(i,x.map_or(Nil,int));
        }
        f.ctx.gc.write(id);
        Ok(1)
    }
    st_edit_finish(f,s,slot,v,c){
        let id=slot-1;
        let value=f.val(v);
        *f.ctx.store.cells.get_mut(&id).unwrap()=value;
        f.ctx.gc.write(id);
        Ok(1)
    }
    st_body(f,s,a,b,c){
        let mut body=Body{descriptor:Some(a),registers:f.regs.len(),probes:f.probes.len(),..Body::default()};
        for d in &f.module.data.bodies[a]{
            if d.candidate{body.reserved.insert(d.item,(Slot::Cell(f.ctx.fresh(),d.mutable),false));}
        }
        f.body=body;Ok(1)
    }
    st_item(f,s,a,b,c){
        // A new body item cannot read the previous item's expression
        // temporaries. Outer builders, match probes and parameters precede
        // this body's register window.
        f.regs.truncate(f.body.registers);
        f.probes.truncate(f.body.probes);
        f.body.item=a;Ok(1)
    }
    st_enter(f,s,a,b,c){f.enter();Ok(1)}
    st_leave(f,s,a,b,c){
        let (env,body)=f.scopes.pop().unwrap();
        f.env=env;
        if let Some(body)=body {f.body=body}
        Ok(1)
    }
    st_literal(f,s,a,b,c){Ok(f.reg(f.module.literals[a].clone()))}
    st_take(f,s,a,b,c){
        // A linear binding gets a temporary handle. Existing handles to
        // the same persistent data still protect snapshots via copy-on-write.
        if a<FIRST || a>>63!=0 {return Ok(a)}
        debug_assert!(a<FIRST+f.pinned);
        let value=std::mem::replace(&mut f.regs[a-FIRST],Nil);
        Ok(f.reg(value))
    }
    // Never let a mutable location escape as the handle of a read.
    // Earlier arguments must survive writes by later arguments.
    st_local(f,s,a,b,c){
        let value=f.argument(a);
        f.regs.truncate(f.body.registers);
        f.regs.push(value);
        f.body.registers=f.regs.len();
        f.pinned=f.body.registers;
        Ok(FIRST+f.pinned-1)
    }
    st_read_local(f,s,a,b,c){
        Ok(f.reg(f.regs[a-FIRST].clone()))
    }
    st_write_local(f,s,a,b,c){
        f.regs[a-FIRST]=f.val(b);Ok(b)
    }
    st_keep(f,s,a,b,c){
        // Pin only the result, never the initializer's other temporaries.
        // A linear local owns its handle. If an initializer happened to
        // return a pinned register, keep a distinct copy before st_take.
        if a>>63!=0 || a<FIRST || (b==0 && a<FIRST+f.pinned) {return Ok(a)}
        let v=f.argument(a);
        f.regs.truncate(f.body.registers);
        f.regs.push(v);
        f.body.registers=f.regs.len();
        f.pinned=f.body.registers;
        Ok(FIRST+f.pinned-1)
    }
    st_capture(f,s,a,b,c){
        let v=match f.captured(a).map_err(|_|report::unknown(f.captured_name(a)))?{
            Slot::Cell(i,_)=>f.ctx.store.cells.get(i).ok_or_else(||report::uninitialized(f.captured_name(a)))?,
            Slot::Value(v)|Slot::Service(v)=>v,
        };
        if let Some(i)=Frame::immediate(v){return Ok(i)}
        let value=v.clone();
        f.regs.push(value);
        Ok(FIRST+f.regs.len()-1)
    }
    st_location(f,s,a,b,c){
        match f.captured(a) {
            Ok(Slot::Cell(i,true)) if f.ctx.store.cells.contains_key(i)=>Ok(*i),
            slot=>{
                let name=f.captured_name(a);
                Err(match slot {
                    Err(_)=>report::unknown(name),
                    Ok(Slot::Cell(i,_)) if !f.ctx.store.cells.contains_key(i)=>report::uninitialized(name),
                    Ok(_)=>report::immutable(name)
                })
            }
        }
    }
    st_import(f,s,a,b,c){
        let value = f.ctx.import(&f.module,a)?;
        Ok(f.reg(value))
    }
    st_lookup(f,s,a,b,c){
        let v=match f.slot(&f.module.data.names[a])?{
            Slot::Cell(i,_)=>&f.ctx.store.cells[i],Slot::Value(v)|Slot::Service(v)=>v,
        };if let Some(i)=Frame::immediate(v){return Ok(i)}
        let value=v.clone();
        f.regs.push(value);
        Ok(FIRST+f.regs.len()-1)
    }
    st_writable(f,s,a,b,c){
        let name=&f.module.data.names[a];
        match f.slot(name)?{Slot::Cell(i,true)=>Ok(*i),_=>Err(report::immutable(name))}
    }
    st_extend(f,s,a,b,c){
        let rhs=f.argument(b);
        f.ctx.gc.write(a);
        let left=f.ctx.store.cells.get_mut(&a).unwrap();
        if !left.extend_collection(&rhs){
            *left=binary("+",left,&rhs).map_err(|e|e.operands("+",left,&rhs))?;
        }
        let result=left.clone();
        Ok(f.reg(result))
    }
    st_assign(f,s,a,b,c){f.ctx.gc.write(a); f.ctx.store.cells.insert(a,f.val(b));Ok(b)}
    st_assoc_word(f,s,slot,callee,key,value,source){
        let fun=f.val(callee);
        let source=f.argument(source);
        let mut source=Some(source);
        if let (Some(i),Some(x))=(integer_word(key),if value==1 {Some(None)} else {integer_word(value).map(Some)}) {
            if i>=0 && fusion::standard(&fun)==Some("assoc") {
                if let (Some(List(Items::Packed(a))),Some(List(Items::Packed(b))))=
                    (source.as_ref(),f.ctx.store.cells.get_mut(&slot)){
                    if Rc::ptr_eq(a,b) {
                        // Release only the expression temporary. Any other
                        // snapshot forces a copy of the touched page.
                        drop(source.take());
                        if list::Pages::store(b,i as usize,x) {
                            f.ctx.gc.write(slot);
                            let result=List(Items::Packed(b.clone()));
                            return Ok(f.reg(result));
                        }
                        source=Some(List(Items::Packed(b.clone())));
                    }
                }
            }
        }
        let args=[f.argument(key),f.argument(value),source.unwrap()];
        f.assoc_assign(slot,fun,args,s)
    }
    st_assoc3(f,s,a,b,c,d,e){
        let args=[f.argument(c),f.argument(d),f.argument(e)];
        f.assoc_assign(a,f.val(b),args,s)
    }
    st_call3(f,s,a,b,c,d){
        let args=[f.argument(b),f.argument(c),f.argument(d)];
        let v=f.ctx.fixed(f.val(a),args,s)?;Ok(f.reg(v))
    }
    st_transfer3(f,s,a,b,c,d){
        let args=vec![f.argument(b),f.argument(c),f.argument(d)];
        f.leave(Flow::Tail(f.val(a),args,s))
    }
    st_assoc_pipe(f,s,a,b,c){let source=f.argument(c);f.assoc_assign(a,f.val(b),[source],s)}
    st_reserve(f,s,a,b,c){f.reserve(a,b);Ok(1)}
    st_bind(f,s,a,b,c){
        if let Some(Reservation{name,slot:Slot::Cell(id,m),captured})=f.reservation.take(){
            // A forward capture or a self edge requires the reserved location.
            // An ordinary immutable binding can hold the value directly.
            let slot=if m||captured {
                f.ctx.initialize(id,f.val(b)); Slot::Cell(id,m)
            } else { Slot::Value(f.val(b)) };
            Rc::make_mut(&mut f.env).insert(name,slot);
        }else if !f.check(a,f.val(b),c&1)?{return fail("Pattern")}
        Ok(b)
    }
    st_iflet(f,s,a,b,c){
        let ok=b!=1 && f.check(a,f.val(b),2)?;
        Ok(2+ok as usize)
    }
    st_probe(f,s,a,b,c){f.probes.push(Probe::new(f.val(a)));Ok(f.probes.len())}
    st_matches(f,s,a,b,c){
        let mut out=vec![];
        let ok=f.probes[b-1].test(&f.module.data.patterns[a],Mode::Match(&f.module.data),f.ctx,&mut out)?;
        if ok{f.scopes.push((f.env.clone(),None));f.install(out,false)}
        Ok(2+ok as usize)
    }
    st_closure(f,s,a,b,c){
        // The optional address is a relocation to the companion scalar entry
        // point emitted for this very lambda, owned by the same loaded image.
        let kernel=if b==0 {None} else {Some(unsafe{std::mem::transmute::<usize,native::Kernel>(b)})};
        let value=f.closure(a,kernel); Ok(f.reg(value))
    }
    // A call-site prediction never grants authority to call arbitrary code.
    // The closure must belong to this module and declaration, with no wrapper.
    st_target(f,s,a,b,c){
        if (FIRST..(1usize<<63)).contains(&a) {
            if let Fun(fun)=&f.regs[a-FIRST] {
                if let Target::Closure{module,id,..}=&fun.target {
                    if Rc::ptr_eq(module,&f.module) && module.data.functions[*id].direct==Some(b) {
                        return Ok(f.ctx.budget(b))
                    }
                }
            }
        }
        Ok(0)
    }
    st_missed(f,s,a,b,c){f.ctx.attempts.entry(a).or_default().miss();Ok(1)}
    st_point(f,s,a,b,c){
        let coord=|w| integer_word(w).and_then(|n|i32::try_from(n).ok()).filter(|n| *n!=i32::MIN);
        if let (Some(x),Some(y))=(coord(a),coord(b)){
            return Ok(f.reg(List(Items::pair([x,y]))))
        }
        let pair=list([f.argument(a),f.argument(b)]);
        Ok(f.reg(pair))
    }
    st_pair(f,s,a,b,c){
        let pair=list([f.argument(a),f.argument(b)]);
        Ok(f.reg(pair))
    }
    st_list(f,s,a,b,c){Ok(f.reg(list([])))}
    st_dict(f,s,a,b,c){Ok(f.reg(Dict(Rc::default())))}
    st_set(f,s,a,b,c){Ok(f.reg(Set(Rc::default())))}
    st_push(f,s,a,b,c){let x=f.argument(b);f.regs[a - FIRST].push(x)?;Ok(a)}
    st_spread(f,s,a,b,c){
        let source=f.val(b);
        if let (List(xs),List(ys))=(&mut f.regs[a-FIRST],&source) {
            xs.extend(ys);
            return Ok(a);
        }
        if !matches!(source,List(_)|Set(_)|Dict(_)|Str(_)|Range(..)|Lazy(_)) {
            return Err(report::not_iterable(&source));
        }
        let mut xs=fast::Cursor::new(&source,false);
        while let Some(x)=xs.next(f.ctx)?{f.regs[a - FIRST].push(x)?;}
        Ok(a)
    }
    st_hash(f,s,a,b,c){f.val(a).hashable()?;Ok(a)}
    st_put(f,s,a,b,c){let (k,v)=(f.argument(b),f.argument(c));f.regs[a - FIRST].put(k,v);Ok(a)}
    st_range(f,s,a,b,c){
        let start=f.val(a);
        let end=(b!=0).then(||f.val(b));
        let op=if c==0 {".."} else {"..="};
        let range=match (&start,&end) {
            (Int(x),None)=>Range(x.clone(),None,c!=0),
            (Int(x),Some(Int(y)))=>Range(x.clone(),Some(y.clone()),c!=0),
            (_,None)=>return Err(Flow::Code("Type").operand(op,&start)),
            (_,Some(end))=>return Err(Flow::Code("Type").operands(op,&start,end)),
        };
        if f.ctx.row_fuel != 0 {
            rows::width(&range)?;
        }
        Ok(f.reg(range))
    }
    // A scan borrows its input for the entire loop. Nil rejects the
    // representation without consuming it or invoking a lazy producer.
    st_scan(f,s,a,b,c){
        if !(FIRST..(1usize<<63)).contains(&a){return Ok(1)}
        let List(xs)=&f.regs[a-FIRST] else {return Ok(1)};
        let value=if c==0 {xs.len() as i64} else {
            let Some(x)=native::element(xs,b) else {return Ok(1)};
            x
        };
        Ok((value as usize)|(1usize<<63))
    }
    st_index_word(f,s,a,b,c){
        let xs=f.argument(a);
        if let (List(items),Some(index))=(&xs,integer_word(b)) {
            let i=if index<0 {items.len().wrapping_add_signed(index as isize)} else {index as usize};
            if let Some(word)=items.load(i){
                return Ok(word.map_or(1,|n| (n as usize)|(1usize<<63)));
            }
            return Ok(f.reg(items.get(i).unwrap_or(Nil)));
        }
        let key=f.argument(b);
        let result=f.ctx.get(&xs,&key).map_err(|e|e.subscript(&xs,&key))?;
        Ok(f.reg(result))
    }
    st_get(f,s,a,b,c){let (xs,key)=(f.argument(a),f.argument(b));let v=f.ctx.get(&xs,&key).map_err(|e|e.subscript(&xs,&key))?;Ok(f.reg(v))}
    st_truth(f,s,a,b,c){Ok(2+f.truth(a) as usize)}
    st_not(f,s,a,b,c){Ok(3-f.truth(a) as usize)}
    st_nil(f,s,a,b,c){Ok(2+(a==1) as usize)}
    st_neg(f,s,a,b,c){
        let v=match &f.val(a){
            Int(x)=>Int(-x),Dec(x)=>decimal(-x)?,
            other=>return Err(Flow::Code("Type").operand("-",other))
        };
        Ok(f.reg(v))
    }
    st_binary(f,s,a,b,c){
        let mut left=f.argument(b);
        let right=f.argument(c);
        let op=&f.module.data.names[a];
        if f.ctx.row_fuel!=0 {f.ctx.row_binary(op,&left,&right)?;}
        if op=="+" && left.extend_collection(&right) {return Ok(f.reg(left));}
        let value=binary(op,&left,&right).map_err(|e|e.operands(op,&left,&right))?;
        Ok(f.reg(value))
    }
    st_parameter(f,s,a,b,c){
        if let Some(word)=f.induction {return Ok(word)}
        Ok(Frame::immediate(&f.regs[a]).unwrap_or(FIRST+a))
    }
    st_resume(f,s,a,word,c){
        // A native loop stopped here. Parameter registers take its state.
        f.regs[a]=int(word as i64);
        Ok(Frame::immediate(&f.regs[a]).unwrap_or(FIRST+a))
    }
    st_fuse(f,s,at,producer,a,b,sink,tail){
        let at=at as Site;
        let args=f.short_args(a,b);
        let producer=f.val(producer);
        let sink=f.val(sink);
        f.ctx.caller_site=at;
        if let Some(result)=f.ctx.fused(&producer,&args,&sink,at,s) {
            return Ok(f.reg(result?));
        }
        let intermediate=f.ctx.apply(producer,args,at)?;
        if tail!=0 {return f.leave(Flow::Tail(sink,vec![intermediate],s))}
        f.ctx.caller_site=s;
        let result=f.ctx.apply(sink,vec![intermediate],s)?;
        Ok(f.reg(result))
    }
    st_call(f,s,a,b,c){
        let fun=f.val(a);
        let value=match (b,c){
            (0,0)=>f.ctx.apply(fun,vec![],s)?,
            (_,0)=>{let x=f.argument(b);f.ctx.fixed(fun,[x],s)?},
            _=>{let args=[f.argument(b),f.argument(c)];f.ctx.fixed(fun,args,s)?}
        };
        Ok(f.reg(value))
    }
    st_transfer(f,s,a,b,c){let args=f.short_args(b,c);f.leave(Flow::Tail(f.val(a),args,s))}
    st_invoke(f,s,a,b,c){let args=f.args(b);let v=f.ctx.apply(f.val(a),args,s)?;Ok(f.reg(v))}
    st_tail(f,s,a,b,c){let args=f.args(b);f.leave(Flow::Tail(f.val(a),args,s))}
    st_return(f,s,a,b,c){f.leave(Flow::Return(f.val(a),s))}
    st_break(f,s,a,b,c){
        let fault=f.ctx.escaped(s);
        f.leave(Flow::Break(f.val(a),fault))
    }
}
