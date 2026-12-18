//! Divisão de um arquivo em segmentos (um por conexão).

/// Tamanho mínimo de um segmento: não vale a pena abrir conexão para menos.
pub const MIN_SEGMENT_SIZE: u64 = 1024 * 1024;

/// Faixa de bytes `[start, end]` (inclusiva) e quanto dela já está em disco.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Segment {
    pub idx: u32,
    pub start: u64,
    pub end: u64,
    pub downloaded: u64,
}

impl Segment {
    /// Tamanho da faixa em bytes (nunca zero).
    pub fn size(&self) -> u64 {
        self.end - self.start + 1
    }

    pub fn is_done(&self) -> bool {
        self.downloaded >= self.size()
    }

    /// Próximo byte a pedir ao servidor.
    pub fn next_offset(&self) -> u64 {
        self.start + self.downloaded
    }
}

/// Planeja os segmentos para um arquivo de `total` bytes com até
/// `connections` conexões, respeitando [`MIN_SEGMENT_SIZE`].
pub fn plan(total: u64, connections: u32) -> Vec<Segment> {
    if total == 0 {
        return Vec::new();
    }
    let max_by_size = total.div_ceil(MIN_SEGMENT_SIZE).max(1);
    let n = u64::from(connections.max(1)).min(max_by_size);
    let base = total / n;
    let extra = total % n;
    let mut out = Vec::with_capacity(n as usize);
    let mut start = 0;
    for i in 0..n {
        let len = base + u64::from(i < extra);
        out.push(Segment {
            idx: i as u32,
            start,
            end: start + len - 1,
            downloaded: 0,
        });
        start += len;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check_cover(total: u64, segs: &[Segment]) {
        assert_eq!(segs.first().unwrap().start, 0);
        assert_eq!(segs.last().unwrap().end, total - 1);
        for w in segs.windows(2) {
            assert_eq!(w[0].end + 1, w[1].start);
        }
        assert_eq!(segs.iter().map(Segment::size).sum::<u64>(), total);
    }

    #[test]
    fn small_file_single_segment() {
        let s = plan(1000, 8);
        assert_eq!(s.len(), 1);
        check_cover(1000, &s);
    }

    #[test]
    fn splits_evenly_with_remainder() {
        let total = 10 * MIN_SEGMENT_SIZE + 3;
        let s = plan(total, 4);
        assert_eq!(s.len(), 4);
        check_cover(total, &s);
    }

    #[test]
    fn limited_by_min_size() {
        let total = 3 * MIN_SEGMENT_SIZE;
        let s = plan(total, 16);
        assert_eq!(s.len(), 3);
        check_cover(total, &s);
    }

    #[test]
    fn zero_size() {
        assert!(plan(0, 4).is_empty());
    }

    #[test]
    fn progress_helpers() {
        let mut s = plan(100, 1)[0];
        assert_eq!(s.next_offset(), 0);
        s.downloaded = 40;
        assert_eq!(s.next_offset(), 40);
        assert!(!s.is_done());
        s.downloaded = 100;
        assert!(s.is_done());
    }
}
