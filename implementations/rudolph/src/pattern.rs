//! Recursive decomposition, shared only along one structural path in a match.
//! Conditional mismatches return false. Producer errors always propagate.
use super::*;
use V::*;
pub type Bindings = Vec<(String, V)>;

#[derive(Clone, Copy)]
pub enum Mode<'a> {
    Required(&'a Data),
    IfLet(&'a Data),
    Match(&'a Data),
}
impl Mode<'_> {
    fn mismatch(self, p: &Pattern, value: &V, ctx: &Context) -> R<bool> {
        let Self::Required(data) = self else {
            return Ok(false);
        };
        let error = report::mismatch(&p.kind, value);
        Err(match data.binding_sites.get(&p.start) {
            Some(&at) => ctx.anchor(error, at),
            None => error.private(),
        })
    }
}

// Bindings never backtrack. Index concrete lists directly, keeping probes
// for lazy producers and for patterns whose observations can be reused.
pub fn bind(
    p: &Pattern,
    value: V,
    mode: Mode<'_>,
    ctx: &mut Context,
    emit: &mut impl FnMut(&str, V),
) -> R<bool> {
    match &p.kind {
        Pat::Wild | Pat::Rest(None) => return Ok(true),
        Pat::Name(n) | Pat::Rest(Some(n)) => {
            emit(n, value);
            return Ok(true);
        }
        Pat::Tag(tag, child) => {
            if value.tag() != tag {
                return mode.mismatch(p, &value, ctx);
            }
            return bind(child, value, mode, ctx, emit);
        }
        Pat::List(items) => {
            if let List(xs) = &value {
                let before = items
                    .iter()
                    .position(|p| matches!(p.kind, Pat::Rest(_)))
                    .unwrap_or(items.len());
                let after = items.len().saturating_sub(before + 1);
                for (i, child) in items.iter().enumerate() {
                    let member = if i < before {
                        xs.get(i).unwrap_or(Nil)
                    } else if i == before {
                        if let Pat::Rest(Some(name)) = &child.kind {
                            let start = before.min(xs.len());
                            let end = xs.len().saturating_sub(after).max(start);
                            emit(name, List(xs.slice(start..end)));
                        }
                        continue;
                    } else {
                        xs.len()
                            .checked_sub(items.len() - i)
                            .filter(|j| *j >= before)
                            .and_then(|j| xs.get(j))
                            .unwrap_or(Nil)
                    };
                    if !bind(child, member, mode, ctx, emit)? {
                        return Ok(false);
                    }
                }
                return Ok(true);
            }
        }
        _ => {}
    }
    let mut out = vec![];
    let success = Probe::new(value).test(p, mode, ctx, &mut out)?;
    if success {
        for (n, v) in out {
            emit(&n, v);
        }
    }
    Ok(success)
}

pub struct Probe {
    subject: V,
    cursor: V,
    cache: Vec<Probe>,
    fields: HashMap<String, Probe>,
    end: bool,
}
impl Probe {
    pub fn new(subject: V) -> Self {
        Self {
            cursor: subject.clone(),
            subject,
            cache: vec![],
            fields: HashMap::new(),
            end: false,
        }
    }
    fn has(&mut self, i: usize, ctx: &mut Context, site: Option<Site>) -> R<bool> {
        while self.cache.len() <= i && !self.end {
            if let List(xs) = &self.subject {
                if let Some(x) = xs.get(self.cache.len()) {
                    self.cache.push(Probe::new(x));
                } else {
                    self.end = true;
                }
            } else {
                // A nested pattern can be the caller of a producer. Restore
                // the outer demand site even if the callback fails.
                let caller = ctx.caller_site;
                ctx.caller_site = site.unwrap_or(caller);
                let next = ctx.probe(&self.cursor);
                ctx.caller_site = caller;
                if let Some((x, tail)) = next? {
                    self.cache.push(Probe::new(x));
                    self.cursor = tail
                } else {
                    self.end = true
                }
            }
        }
        Ok(i < self.cache.len())
    }
    fn remainder(&self, i: usize, ctx: &mut Context) -> R<V> {
        if let List(xs) = &self.subject {
            return Ok(List(xs.slice(i.min(xs.len())..xs.len())));
        }
        if let Lazy(s) = &self.cursor {
            let mut tail = (**s).clone();
            let mut prefix: im_rc::Vector<_> = self
                .cache
                .iter()
                .skip(i)
                .map(|p| p.subject.clone())
                .collect();
            prefix.iter().for_each(|x| tail.reach.join(x));
            prefix.extend(std::mem::take(&mut tail.prefix));
            tail.prefix = prefix;
            // End may already have been observed by an earlier arm.
            tail.ended |= self.end;
            return Ok(Lazy(Rc::new(tail)));
        }
        if i >= self.cache.len() {
            return Ok(self.cursor.clone());
        }
        let mut xs = self.subject.clone();
        for _ in 0..i {
            xs = ctx.probe(&xs)?.unwrap().1
        }
        Ok(xs)
    }
    pub fn test(
        &mut self,
        p: &Pattern,
        mode: Mode<'_>,
        ctx: &mut Context,
        out: &mut Bindings,
    ) -> R<bool> {
        let matching = matches!(mode, Mode::Match(_));
        Ok(match &p.kind {
            Pat::Wild | Pat::Rest(None) => true,
            Pat::Name(n) | Pat::Rest(Some(n)) => {
                out.push((n.clone(), self.subject.clone()));
                true
            }
            Pat::Tag(tag, child) => {
                if self.subject.tag() != tag {
                    return mode.mismatch(p, &self.subject, ctx);
                }
                self.test(child, mode, ctx, out)?
            }
            Pat::Lit(l) => self.subject == literal(l),
            Pat::Range(a, b, inc) => {
                let Int(x) = &self.subject else {
                    return Ok(false);
                };
                let a = a.parse::<Integer>().unwrap();
                if let Some(b) = b {
                    let b = b.parse::<Integer>().unwrap();
                    if b < a {
                        x <= &a && (x > &b || *inc && x == &b)
                    } else {
                        x >= &a && (x < &b || *inc && x == &b)
                    }
                } else {
                    x >= &a
                }
            }
            Pat::Dict(entries, rest) => {
                let Dict(d) = &self.subject else {
                    return mode.mismatch(p, &self.subject, ctx);
                };
                for (key, test) in entries {
                    let v = d.get(&string(key.as_str()));
                    if v.is_none() && matching {
                        return Ok(false);
                    }
                    let child = self
                        .fields
                        .entry(key.clone())
                        .or_insert_with(|| Probe::new(v.cloned().unwrap_or(Nil)));
                    if !child.test(test, mode, ctx, out)? {
                        return Ok(false);
                    }
                }
                if let Some(r) = rest {
                    if let Pat::Rest(Some(name)) = &r.kind {
                        let remaining = d
                            .iter()
                            .filter(|(k, _)| {
                                !entries.iter().any(|(n, _)| matches!(k,Str(s) if &**s==n))
                            })
                            .cloned()
                            .collect();
                        out.push((name.clone(), Dict(Rc::new(remaining))))
                    }
                }
                true
            }
            Pat::List(items) => {
                let before = items
                    .iter()
                    .position(|p| matches!(p.kind, Pat::Rest(_)))
                    .unwrap_or(items.len());
                let rest = items.get(before);
                let after = items.len().saturating_sub(before + 1);
                match &self.subject {
                    List(v)
                        if matching
                            && (v.len() < before + after
                                || rest.is_none() && v.len() != before) =>
                    {
                        return Ok(false)
                    }
                    List(_) | Lazy(_) | Range(..) => {}
                    _ => return mode.mismatch(p, &self.subject, ctx),
                }
                let site = if matches!(self.subject, Lazy(_)) {
                    let data = match mode {
                        Mode::Required(d) | Mode::IfLet(d) | Mode::Match(d) => d,
                    };
                    data.binding_sites.get(&p.start).copied()
                } else {
                    None
                };
                for (i, child) in items.iter().take(before).enumerate() {
                    if self.has(i, ctx, site)? {
                        if !self.cache[i].test(child, mode, ctx, out)? {
                            return Ok(false);
                        }
                    } else if matching || !Probe::new(Nil).test(child, mode, ctx, out)? {
                        return Ok(false);
                    }
                }
                let Some(rest) = rest else {
                    return Ok(!matching || !self.has(before, ctx, site)?);
                };
                if after == 0 {
                    if let Pat::Rest(Some(n)) = &rest.kind {
                        out.push((n.clone(), self.remainder(before, ctx)?))
                    }
                    return Ok(true);
                }
                while self.has(self.cache.len(), ctx, site)? {}
                let n = self.cache.len();
                if matching && n < before + after {
                    return Ok(false);
                }
                if let Pat::Rest(Some(name)) = &rest.kind {
                    let mid = self
                        .cache
                        .iter()
                        .skip(before)
                        .take(n.saturating_sub(before + after))
                        .map(|p| p.subject.clone());
                    out.push((name.clone(), list(mid)))
                }
                for (j, child) in items[before + 1..].iter().enumerate() {
                    if n + j >= before + after {
                        if !self.cache[n + j - after].test(child, mode, ctx, out)? {
                            return Ok(false);
                        }
                    } else if !Probe::new(Nil).test(child, mode, ctx, out)? {
                        return Ok(false);
                    }
                }
                true
            }
        })
    }
}
