//! Descompresión DEFLATE (RFC 1951), sin cabecera zlib.

/// Descomprime y devuelve también cuántos bytes de entrada se usaron.
/// `None` si los datos están dañados o superan `limit` bytes.
pub fn inflate(data: &[u8], limit: usize) -> Option<(Vec<u8>, usize)> {
    let mut bits = Bits { data, at: 0 };
    let mut out = Vec::new();
    loop {
        let last = bits.take(1)?;
        match bits.take(2)? {
            0 => {
                bits.at = bits.at.div_ceil(8) * 8;
                let len = bits.take(16)?;
                if bits.take(16)? != len ^ 0xffff || out.len() + len as usize > limit {
                    return None;
                }
                for _ in 0..len {
                    out.push(bits.take(8)? as u8);
                }
            }
            1 => {
                let mut lengths = [8u8; 288];
                lengths[144..256].fill(9);
                lengths[256..280].fill(7);
                block(&mut bits, &mut out, limit, &Huffman::new(&lengths), &Huffman::new(&[5; 30]))?;
            }
            2 => {
                let (literals, distances) = tables(&mut bits)?;
                block(&mut bits, &mut out, limit, &literals, &distances)?;
            }
            _ => return None,
        }
        if last == 1 {
            return Some((out, bits.at.div_ceil(8)));
        }
    }
}

struct Bits<'a> {
    data: &'a [u8],
    /// Posición en bits.
    at: usize,
}

impl Bits<'_> {
    fn take(&mut self, count: u32) -> Option<u32> {
        let mut v = 0;
        for i in 0..count {
            let byte = *self.data.get(self.at / 8)?;
            v |= ((byte >> (self.at % 8)) as u32 & 1) << i;
            self.at += 1;
        }
        Some(v)
    }
}

/// Código canónico: cuántos símbolos hay de cada longitud y en qué orden.
struct Huffman {
    count: [u16; 16],
    symbols: Vec<u16>,
}

impl Huffman {
    fn new(lengths: &[u8]) -> Huffman {
        let mut count = [0u16; 16];
        for &l in lengths {
            count[l as usize] += 1;
        }
        count[0] = 0;
        let symbols = (1..16u8)
            .flat_map(|len| lengths.iter().enumerate().filter(move |(_, &l)| l == len).map(|(s, _)| s as u16))
            .collect();
        Huffman { count, symbols }
    }

    fn read(&self, bits: &mut Bits) -> Option<u16> {
        let (mut code, mut first, mut index) = (0u32, 0u32, 0u32);
        for len in 1..16 {
            code |= bits.take(1)?;
            let n = self.count[len] as u32;
            if code < first + n {
                return self.symbols.get((index + code - first) as usize).copied();
            }
            index += n;
            first = (first + n) << 1;
            code <<= 1;
        }
        None
    }
}

fn tables(bits: &mut Bits) -> Option<(Huffman, Huffman)> {
    const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
    let literals = bits.take(5)? as usize + 257;
    let distances = bits.take(5)? as usize + 1;
    let codes = bits.take(4)? as usize + 4;
    let mut small = [0u8; 19];
    for &i in &ORDER[..codes] {
        small[i] = bits.take(3)? as u8;
    }
    let small = Huffman::new(&small);
    let mut lengths = Vec::with_capacity(literals + distances);
    while lengths.len() < literals + distances {
        let (value, times) = match small.read(bits)? {
            s @ 0..=15 => (s as u8, 1),
            16 => (*lengths.last()?, 3 + bits.take(2)?),
            17 => (0, 3 + bits.take(3)?),
            _ => (0, 11 + bits.take(7)?),
        };
        lengths.extend(std::iter::repeat_n(value, times as usize));
    }
    if lengths.len() != literals + distances {
        return None;
    }
    Some((Huffman::new(&lengths[..literals]), Huffman::new(&lengths[literals..])))
}

fn block(bits: &mut Bits, out: &mut Vec<u8>, limit: usize, literals: &Huffman, distances: &Huffman) -> Option<()> {
    const BASE: [u16; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258,
    ];
    const EXTRA: [u8; 29] = [
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
    ];
    const DIST: [u16; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289,
        16385, 24577,
    ];
    loop {
        let symbol = literals.read(bits)? as usize;
        if symbol == 256 {
            return Some(());
        }
        if symbol < 256 {
            if out.len() >= limit {
                return None;
            }
            out.push(symbol as u8);
            continue;
        }
        let i = symbol - 257;
        let len = *BASE.get(i)? as usize + bits.take(EXTRA[i] as u32)? as usize;
        let d = distances.read(bits)? as usize;
        let back = *DIST.get(d)? as usize + bits.take((d as u32 / 2).saturating_sub(1))? as usize;
        if back > out.len() || out.len() + len > limit {
            return None;
        }
        for _ in 0..len {
            out.push(out[out.len() - back]);
        }
    }
}
