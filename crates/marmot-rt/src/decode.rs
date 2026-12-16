use super::*;
use serde::de::{DeserializeSeed, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use std::fmt;

// ---------- `json.decode` in one pass ----------
// The text is read once and each value is made as it is read, straight from the type
// description (serde `DeserializeSeed`), with no `serde_json::Value` tree in between. It
// accepts exactly what the tree path (`decode_at`) accepts and builds the same value; whatever
// it does not handle (a union, a `Map`, a literal, a decimal, an `Option`) is read into a tree
// for that one value and given to `decode_at`. On any failure the caller runs the tree path
// over the whole text, which says where and why (so error messages stay path-precise).

/// A value made by the decoder that is dropped again unless it is taken.
pub(crate) struct Owned(V, bool);

impl Owned {
    fn take(mut self) -> V {
        self.1 = false;
        self.0
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        if self.1 {
            marmot_drop(self.0);
        }
    }
}

/// The elements of an array while it is being read.
struct Items {
    v: Vec<V>,
    heap: bool,
}

impl Drop for Items {
    fn drop(&mut self) {
        if self.heap {
            self.v.iter().for_each(|x| marmot_drop(*x));
        }
    }
}

struct Seed<'a> {
    t: &'a D,
    ds: &'a Descs,
    lenient: bool,
}

struct Int;
struct Float;
struct Bool;
struct Str;
struct Arr<'a>(&'a D, &'a Seed<'a>);
struct Rec<'a>(&'a [(String, D)], i64, &'a Seed<'a>);
struct Key<'a>(&'a [(String, D)], usize);

impl<'de> DeserializeSeed<'de> for Seed<'_> {
    type Value = Owned;

    fn deserialize<De: Deserializer<'de>>(self, d: De) -> Result<Owned, De::Error> {
        use serde::de::Error;
        match deref(self.t, self.ds) {
            D::Int => d.deserialize_any(Int).map(|x| Owned(x, false)),
            D::Float => d.deserialize_any(Float).map(|x| Owned(x, false)),
            D::Bool => d.deserialize_bool(Bool).map(|x| Owned(x, false)),
            D::Str => d.deserialize_str(Str).map(|x| Owned(x, true)),
            D::Arr(e) => d.deserialize_seq(Arr(e, &self)),
            D::Rec(fs, sh) => d.deserialize_map(Rec(fs, *sh, &self)),
            other => {
                let tree = <serde_json::Value as serde::Deserialize>::deserialize(d)?;
                match decode_at(&tree, other, self.ds, self.lenient, &mut "$".to_string()) {
                    Ok(x) => Ok(Owned(x, heap(other, self.ds))),
                    Err(m) => Err(De::Error::custom(m)),
                }
            }
        }
    }
}

impl Visitor<'_> for Int {
    type Value = i64;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("an integer")
    }

    fn visit_i64<E: serde::de::Error>(self, n: i64) -> Result<i64, E> {
        if exact_int(n) {
            Ok(n)
        } else {
            Err(E::custom("not exact"))
        }
    }

    fn visit_u64<E: serde::de::Error>(self, n: u64) -> Result<i64, E> {
        i64::try_from(n).map_err(E::custom).and_then(|n| self.visit_i64(n))
    }

    fn visit_f64<E: serde::de::Error>(self, x: f64) -> Result<i64, E> {
        if x.fract() == 0.0 && x.abs() < 9_007_199_254_740_992.0 {
            Ok(x as i64)
        } else {
            Err(E::custom("not an integer"))
        }
    }
}

impl Visitor<'_> for Float {
    type Value = i64;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a number")
    }

    fn visit_i64<E: serde::de::Error>(self, n: i64) -> Result<i64, E> {
        Ok((n as f64).to_bits() as i64)
    }

    fn visit_u64<E: serde::de::Error>(self, n: u64) -> Result<i64, E> {
        Ok((n as f64).to_bits() as i64)
    }

    fn visit_f64<E: serde::de::Error>(self, x: f64) -> Result<i64, E> {
        Ok(x.to_bits() as i64)
    }
}

impl Visitor<'_> for Bool {
    type Value = i64;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a boolean")
    }

    fn visit_bool<E: serde::de::Error>(self, b: bool) -> Result<i64, E> {
        Ok(i64::from(b))
    }
}

impl Visitor<'_> for Str {
    type Value = V;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a string")
    }

    fn visit_str<E: serde::de::Error>(self, x: &str) -> Result<V, E> {
        Ok(new_str(x.to_string()))
    }

    fn visit_string<E: serde::de::Error>(self, x: String) -> Result<V, E> {
        Ok(new_str(x))
    }
}

impl<'de> Visitor<'de> for Arr<'_> {
    type Value = Owned;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("an array")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Owned, A::Error> {
        let (e, outer) = (self.0, self.1);
        let mut items = Items { v: Vec::new(), heap: heap(e, outer.ds) };
        while let Some(x) = seq.next_element_seed(Seed { t: e, ds: outer.ds, lenient: outer.lenient })? {
            items.v.push(x.take());
        }
        let heap = items.heap;
        let v = std::mem::take(&mut items.v);
        Ok(Owned(new_arr(i64::from(heap), v), true))
    }
}

impl<'de> Visitor<'de> for Rec<'_> {
    type Value = Owned;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("an object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Owned, A::Error> {
        use serde::de::Error;
        let (fs, shape, outer) = (self.0, self.1, self.2);
        let n = fs.len();
        // the fields' values wait here until all are known (on the stack for ordinary records)
        let mut small: [Option<Owned>; 16] = Default::default();
        let mut wide: Vec<Option<Owned>> = Vec::new();
        let slots: &mut [Option<Owned>] = if n <= 16 {
            &mut small[..n]
        } else {
            wide.resize_with(n, || None);
            &mut wide
        };
        let mut next = 0;
        while let Some(i) = map.next_key_seed(Key(fs, next))? {
            match i {
                Some(i) => {
                    let x = map.next_value_seed(Seed { t: &fs[i].1, ds: outer.ds, lenient: outer.lenient })?;
                    slots[i] = Some(x);
                    next = i + 1;
                }
                None if outer.lenient => {
                    map.next_value::<IgnoredAny>()?;
                }
                None => return Err(A::Error::custom("unknown field")),
            }
        }
        // a missing field is `null` (an `Option` is then none) when lenient, else an error
        for (i, slot) in slots.iter_mut().enumerate() {
            if slot.is_none() {
                if !outer.lenient {
                    return Err(A::Error::custom("missing field"));
                }
                let ft = &fs[i].1;
                match decode_at(&serde_json::Value::Null, ft, outer.ds, true, &mut "$".to_string()) {
                    Ok(x) => *slot = Some(Owned(x, heap(ft, outer.ds))),
                    Err(m) => return Err(A::Error::custom(m)),
                }
            }
        }
        let mut flags = [false; 64];
        let wide: Vec<bool>;
        let hb: &[bool] = if n <= 64 {
            for (i, (_, ft)) in fs.iter().enumerate() {
                flags[i] = heap(ft, outer.ds);
            }
            &flags[..n]
        } else {
            wide = fs.iter().map(|(_, ft)| heap(ft, outer.ds)).collect();
            &wide
        };
        let p = alloc_rec(hb, shape);
        for (i, slot) in slots.iter_mut().enumerate() {
            set_field(p, i, slot.take().map_or(0, Owned::take));
        }
        Ok(Owned(p, true))
    }
}

impl<'de> DeserializeSeed<'de> for Key<'_> {
    type Value = Option<usize>;

    fn deserialize<D2: Deserializer<'de>>(self, d: D2) -> Result<Option<usize>, D2::Error> {
        d.deserialize_str(self)
    }
}

impl Visitor<'_> for Key<'_> {
    type Value = Option<usize>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a key")
    }

    fn visit_str<E: serde::de::Error>(self, k: &str) -> Result<Option<usize>, E> {
        let (fs, hint) = (self.0, self.1);
        // the fields come in name order when marmot wrote them: try the next one first
        if fs.get(hint).is_some_and(|f| f.0 == k) {
            return Ok(Some(hint));
        }
        Ok(fs.iter().position(|f| f.0 == k))
    }
}

/// `text` as a value of type `t`, or `None` when it does not fit or is not JSON (the caller
/// then reads it the slow way to find out why).
pub(crate) fn decode_fast(text: &str, t: &D, ds: &Descs, lenient: bool) -> Option<V> {
    let mut de = serde_json::Deserializer::from_str(text);
    let x = Seed { t, ds, lenient }.deserialize(&mut de).ok()?;
    de.end().ok()?;
    Some(x.take())
}
