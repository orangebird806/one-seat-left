//! Tiny CPU-only forward pass. Dimensions are fixed by the policy, not the file.
//! Input-major storage keeps the inner accumulation loop contiguous.
pub struct Matrix<const I: usize, const O: usize> {
    pub bias: [f32; O],
    pub rows: Vec<[f32; O]>,
}

pub fn header(bytes: &mut &[u8], layers: u32) -> Result<(), String> {
    if bytes.len() < 8 || &bytes[..4] != b"TMN1" || bytes[4..8] != layers.to_le_bytes() {
        return Err("Unsupported model format".into());
    }
    *bytes = &bytes[8..];
    Ok(())
}

#[inline(always)]
pub fn add<const O: usize>(y: &mut [f32; O], row: &[f32; O], x: f32) {
    for j in 0..O {
        y[j] += row[j] * x;
    }
}

#[inline]
fn accumulate<const B: usize, const O: usize>(
    y: &mut [f32; O],
    rows: &[[f32; O]],
    x: &[f32],
    active: &[usize],
) {
    // Keeping one output in registers across a few input rows reduces
    // loads/stores. Keep the multiply-add order identical to the simple loop.
    let (groups, tail) = active.as_chunks::<B>();
    for group in groups {
        let selected = group.map(|i| (&rows[i], x[i]));
        for (j, v) in y.iter_mut().enumerate() {
            for (row, w) in &selected {
                *v += row[j] * w;
            }
        }
    }
    for &i in tail {
        add(y, &rows[i], x[i]);
    }
}

#[inline]
pub(super) fn add_sparse<const I: usize, const O: usize>(
    y: &mut [f32; O],
    rows: &[[f32; O]],
    x: &[f32; I],
    active: impl Fn(f32) -> bool,
) {
    // Collect active rows in input order. This keeps a hard-to-predict
    // branch out of the vector loop, without changing any float sums.
    let mut indices = [0; I];
    let mut count = 0;
    for (i, &v) in x.iter().enumerate() {
        indices[count] = i;
        count += usize::from(active(v));
    }
    if O >= 128 {
        accumulate::<6, O>(y, rows, x, &indices[..count]);
    } else {
        accumulate::<3, O>(y, rows, x, &indices[..count]);
    }
}

impl<const I: usize, const O: usize> Matrix<I, O> {
    pub fn read(bytes: &mut &[u8]) -> Result<Self, String> {
        if bytes.len() < 8 + (I + 1) * O * 4
            || bytes[..4] != (I as u32).to_le_bytes()
            || bytes[4..8] != (O as u32).to_le_bytes()
        {
            return Err("Unexpected network dimensions".into());
        }
        *bytes = &bytes[8..];
        let mut array = || -> Result<[f32; O], String> {
            let mut row = [0.; O];
            for x in &mut row {
                *x = f32::from_le_bytes(bytes[..4].try_into().unwrap());
                *bytes = &bytes[4..];
                if !x.is_finite() || x.abs() > 1e3 {
                    return Err("Invalid network weights".into());
                }
            }
            Ok(row)
        };
        let bias = array()?;
        let rows = (0..I).map(|_| array()).collect::<Result<Vec<_>, _>>()?;
        Ok(Self { bias, rows })
    }

    #[inline]
    fn sparse(&self, x: &[f32; I], active: impl Fn(f32) -> bool) -> [f32; O] {
        let mut y = self.bias;
        add_sparse(&mut y, &self.rows, x, active);
        y
    }

    #[inline]
    pub fn linear(&self, x: &[f32; I]) -> [f32; O] {
        self.sparse(x, |v| v != 0.)
    }

    #[inline]
    pub fn relu_linear(&self, x: &[f32; I]) -> [f32; O] {
        self.sparse(x, |v| v > 0.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check<const O: usize>() {
        let m = Matrix::<192, O> {
            bias: [0.17; O],
            rows: (0..192)
                .map(|i| std::array::from_fn(|j| ((73 * i + j) % 11) as f32 * 0.7 - 4.))
                .collect(),
        };
        for x in [
            [0.; 192],
            [0.77; 192],
            [-1.; 192],
            std::array::from_fn(|i| ((i * 17) % 9) as f32 - 4.),
            std::array::from_fn(|i| if i < 19 { i as f32 * 0.1 + 1. } else { 0. }),
        ] {
            for relu in [false, true] {
                let mut y = m.bias;
                for (&v, w) in x.iter().zip(&m.rows) {
                    let active = if relu { v > 0. } else { v != 0. };
                    if active {
                        add(&mut y, w, v);
                    }
                }
                let actual = if relu {
                    m.relu_linear(&x)
                } else {
                    m.linear(&x)
                };
                assert_eq!(actual.map(f32::to_bits), y.map(f32::to_bits));
            }
        }
    }
    #[test]
    fn sparse_accumulation_preserves_input_order() {
        check::<5>();
        check::<90>();
        check::<128>();
        check::<192>();
    }
}
