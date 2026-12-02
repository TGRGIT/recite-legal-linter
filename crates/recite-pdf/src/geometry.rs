//! Geometry: the affine matrix a content stream positions everything through.

use lopdf::Object;

use crate::object;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Matrix {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    e: f64,
    f: f64,
}

impl Matrix {
    pub(crate) const IDENTITY: Matrix = Matrix::new(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);

    pub(crate) const fn new(a: f64, b: f64, c: f64, d: f64, e: f64, f: f64) -> Matrix {
        Matrix { a, b, c, d, e, f }
    }

    /// The matrix the six operands of `cm` and `Tm` spell, or `None` when there are
    /// fewer than six.
    pub(crate) fn from_operands(v: &[Object]) -> Option<Matrix> {
        let [a, b, c, d, e, f, ..] = v else {
            return None;
        };
        Some(Matrix::new(
            object::num(a),
            object::num(b),
            object::num(c),
            object::num(d),
            object::num(e),
            object::num(f),
        ))
    }

    pub(crate) fn translate(tx: f64, ty: f64) -> Matrix {
        Matrix::new(1.0, 0.0, 0.0, 1.0, tx, ty)
    }

    /// `self × m`, in PDF's row-vector convention.
    pub(crate) fn then(self, m: Matrix) -> Matrix {
        Matrix {
            a: self.a * m.a + self.b * m.c,
            b: self.a * m.b + self.b * m.d,
            c: self.c * m.a + self.d * m.c,
            d: self.c * m.b + self.d * m.d,
            e: self.e * m.a + self.f * m.c + m.e,
            f: self.e * m.b + self.f * m.d + m.f,
        }
    }

    pub(crate) fn apply(&self, x: f64, y: f64) -> (f64, f64) {
        (
            self.a * x + self.c * y + self.e,
            self.b * x + self.d * y + self.f,
        )
    }

    /// How long the unit y vector comes out — the type size, once transformed.
    pub(crate) fn y_scale(&self) -> f64 {
        (self.b * self.b + self.d * self.d).sqrt()
    }

    /// Is the text still running left to right? A watermark set on the diagonal is not
    /// prose, and has no position in the reading order worth guessing at.
    pub(crate) fn upright(&self) -> bool {
        self.a > 0.0 && self.a.abs() > self.b.abs()
    }
}
