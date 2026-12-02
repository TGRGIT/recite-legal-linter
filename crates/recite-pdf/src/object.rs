//! Reading values out of PDF objects.

use lopdf::Object;

pub(crate) fn num(o: &Object) -> f64 {
    match o {
        Object::Integer(i) => *i as f64,
        Object::Real(r) => f64::from(*r),
        _ => 0.0,
    }
}
