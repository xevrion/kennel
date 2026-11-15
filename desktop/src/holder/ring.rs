//! The last of a held tab's output, kept so a client that comes back gets
//! what it missed. Bytes are counted from the program's start, so a client
//! names where it left off with one number.

use std::collections::VecDeque;

pub struct Ring {
    bytes: VecDeque<u8>,
    // How many bytes came before the oldest one still kept.
    start: u64,
    room: usize,
}

impl Ring {
    pub fn new(room: usize) -> Ring {
        Ring {
            bytes: VecDeque::new(),
            start: 0,
            room,
        }
    }

    pub fn push(&mut self, bytes: &[u8]) {
        // Only the last `room` of a write bigger than the ring can stay.
        let keep = &bytes[bytes.len().saturating_sub(self.room)..];
        let over = (self.bytes.len() + keep.len()).saturating_sub(self.room);
        self.bytes.drain(..over);
        self.start += (over + bytes.len() - keep.len()) as u64;
        self.bytes.extend(keep);
    }

    // Everything written so far, counted from the program's start.
    pub fn end(&self) -> u64 {
        self.start + self.bytes.len() as u64
    }

    // What came from `since` on, where that starts (later than `since` when
    // the ring has let it go), and whether some of it was let go. A client
    // that claims to have seen more than was written gets nothing, from the
    // end.
    pub fn since(&self, since: u64) -> (u64, bool, Vec<u8>) {
        let from = since.clamp(self.start, self.end());
        let skip = (from - self.start) as usize;
        let bytes = self.bytes.range(skip..).copied().collect();
        (from, since < self.start, bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_client_gets_what_came_after_where_it_left_off() {
        let mut ring = Ring::new(16);
        ring.push(b"hello ");
        ring.push(b"world");
        assert_eq!(ring.end(), 11);
        assert_eq!(ring.since(6), (6, false, b"world".to_vec()));
        assert_eq!(ring.since(0), (0, false, b"hello world".to_vec()));
        assert_eq!(ring.since(11), (11, false, Vec::new()));
        assert_eq!(ring.since(99), (11, false, Vec::new()));
    }

    #[test]
    fn once_full_the_oldest_bytes_go_and_the_count_says_so() {
        let mut ring = Ring::new(8);
        ring.push(b"0123456789");
        assert_eq!(ring.since(0), (2, true, b"23456789".to_vec()));
        ring.push(b"ab");
        assert_eq!(ring.end(), 12);
        assert_eq!(ring.since(0), (4, true, b"456789ab".to_vec()));
        assert_eq!(ring.since(10), (10, false, b"ab".to_vec()));
    }

    #[test]
    fn many_small_writes_keep_the_same_last_bytes_as_one_big_one() {
        let text: Vec<u8> = (0..=255u8).cycle().take(5000).collect();
        let mut whole = Ring::new(300);
        whole.push(&text);
        let mut pieces = Ring::new(300);
        for piece in text.chunks(7) {
            pieces.push(piece);
        }
        assert_eq!(whole.since(0), pieces.since(0));
        assert_eq!(whole.since(0).2, text[text.len() - 300..]);
    }
}
