//! Uniform 256-frame partitions, mono input and packed complex stereo output.
const N: usize = 512;
const H: usize = N / 2;
type Bin = [f32; 2];
type Block = [Bin; N];
fn mul(a: Bin, b: Bin) -> Bin {
    [a[0] * b[0] - a[1] * b[1], a[0] * b[1] + a[1] * b[0]]
}
fn fft(block: &mut Block, roots: &[Bin; H], inverse: bool) {
    for i in 0..N {
        let j = i.reverse_bits() >> (usize::BITS - N.ilog2());
        if i < j {
            block.swap(i, j);
        }
    }
    for power in 1..=N.ilog2() {
        let size = 1 << power;
        for part in block.chunks_exact_mut(size) {
            let (l, r) = part.split_at_mut(size / 2);
            for (i, (a, b)) in l.iter_mut().zip(r).enumerate() {
                let mut w = roots[i * (N / size)];
                if inverse {
                    w[1] = -w[1];
                }
                let t = mul(*b, w);
                *b = [a[0] - t[0], a[1] - t[1]];
                *a = [a[0] + t[0], a[1] + t[1]];
            }
        }
    }
}
/// Stereo late return with a mono send at 48 kHz.
#[derive(Clone)]
pub struct Return {
    roots: [Bin; H],
    impulse: std::sync::Arc<[Block]>,
    valid: usize,
    history: Vec<Block>,
    cursor: usize,
    input: Block,
    output: Block,
    at: usize,
    remaining: usize,
}
impl Return {
    #[must_use]
    pub fn resident_bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + (self.impulse.len() + self.history.capacity()) * std::mem::size_of::<Block>()
    }
    /// # Errors
    /// Reject more than eight responses, empty or oversized responses,
    /// non-finite values and coefficients outside ±4.
    pub fn prepare(irs: &[Vec<Bin>]) -> Result<Vec<Self>, String> {
        if irs.len() > 8 {
            return Err("at most eight convolution returns".into());
        }
        let mut roots = [[0.; 2]; H];
        for (i, w) in (0u16..).zip(&mut roots) {
            let (s, c) = (-std::f32::consts::TAU * f32::from(i) / 512.).sin_cos();
            *w = [c, s];
        }
        irs.iter()
            .map(|ir| {
                if ir.is_empty()
                    || ir.len() > 96000
                    || ir.iter().flatten().any(|v| !(-4.0..=4.).contains(v))
                {
                    return Err("invalid 48 kHz impulse".into());
                }
                let impulse: Vec<_> = ir
                    .chunks(H)
                    .map(|p| {
                        let mut b = [[0.; 2]; N];
                        for (src, dst) in p.iter().zip(&mut b) {
                            *dst = src.map(|x| x / 512.);
                        }
                        fft(&mut b, &roots, false);
                        b
                    })
                    .collect();
                Ok(Self {
                    roots,
                    history: vec![[[0.; 2]; N]; impulse.len()],
                    impulse: impulse.into(),
                    valid: 0,
                    cursor: 0,
                    input: [[0.; 2]; N],
                    output: [[0.; 2]; N],
                    at: 0,
                    remaining: 0,
                })
            })
            .collect()
    }
    /// Add the delayed stereo return into interleaved output.
    /// Stops at the shorter buffer. Keep 256 frames of delay in the timing budget.
    pub fn add(&mut self, send: &[f32], out: &mut [f32]) {
        for (&x, pair) in send.iter().zip(out.as_chunks_mut::<2>().0) {
            if x != 0. {
                self.remaining = self.impulse.len() + 2;
            }
            if self.remaining == 0 {
                continue;
            }
            self.input[self.at][0] = x;
            pair[0] += self.output[self.at][0];
            pair[1] += self.output[self.at][1];
            self.at += 1;
            if self.at == H {
                self.step();
                self.at = 0;
                self.remaining -= 1;
            }
        }
    }
    // Invalidate delay history in bounded time when the audition target changes.
    pub(super) fn clear(&mut self) {
        self.valid = 0;
        self.remaining = 0;
        self.at = 0;
        self.output.fill([0.; 2]);
    }
    fn step(&mut self) {
        let count = self.impulse.len();
        self.history[self.cursor] = self.input;
        fft(&mut self.history[self.cursor], &self.roots, false);
        let mut block = [[0.; 2]; N];
        self.valid = (self.valid + 1).min(count);
        for (k, h) in self.impulse[..self.valid].iter().enumerate() {
            let x = &self.history[(self.cursor + count - k) % count];
            for ((out, a), b) in block.iter_mut().zip(x).zip(h) {
                let v = mul(*a, *b);
                out[0] += v[0];
                out[1] += v[1];
            }
        }
        self.cursor = (self.cursor + 1) % count;
        fft(&mut block, &self.roots, true);
        for (i, x) in block.iter_mut().take(H).enumerate() {
            x[0] += self.output[i + H][0];
            x[1] += self.output[i + H][1];
        }
        self.output = block;
    }
}
