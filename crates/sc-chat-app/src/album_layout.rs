use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub const ALBUM_WIDTH: u32 = 380;
pub const ALBUM_GAP: u32 = 2;

const SINGLE_MAX_HEIGHT: f64 = 420.0;
const SINGLE_MIN_WIDTH: f64 = 200.0;
const ROW_MIN: f64 = 72.0;
const ROW_MAX: f64 = 280.0;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatAlbumTile {
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatAlbumBox {
    pub width: u32,
    pub height: u32,
    pub tiles: Vec<ChatAlbumTile>,
}

fn ratio(w: u32, h: u32, min: f64, max: f64) -> f64 {
    let raw = if w > 0 && h > 0 {
        f64::from(w) / f64::from(h)
    } else {
        1.0
    };
    raw.clamp(min, max)
}

fn single(w: u32, h: u32) -> ChatAlbumBox {
    let aspect = ratio(w, h, 0.5, 2.4);
    let mut width = f64::from(ALBUM_WIDTH);
    let mut height = width / aspect;
    if height > SINGLE_MAX_HEIGHT {
        height = SINGLE_MAX_HEIGHT;
        width = (height * aspect).max(SINGLE_MIN_WIDTH);
    }
    let width = width.round() as u32;
    let height = height.round() as u32;
    ChatAlbumBox {
        width,
        height,
        tiles: vec![ChatAlbumTile {
            left: 0,
            top: 0,
            width,
            height,
        }],
    }
}

fn rows(sizes: &[(u32, u32)], pattern: &[usize]) -> ChatAlbumBox {
    let mut tiles = Vec::with_capacity(sizes.len());
    let mut top = 0u32;
    let mut start = 0usize;
    for &count in pattern {
        let slice = &sizes[start..start + count];
        let aspects: Vec<f64> = slice.iter().map(|&(w, h)| ratio(w, h, 0.66, 1.5)).collect();
        let free = f64::from(ALBUM_WIDTH.saturating_sub(ALBUM_GAP * (count as u32 - 1)));
        let sum: f64 = aspects.iter().sum();
        let height = (free / sum).clamp(ROW_MIN, ROW_MAX).round() as u32;
        let mut left = 0u32;
        for (index, aspect) in aspects.iter().enumerate() {
            let width = if index + 1 == count {
                ALBUM_WIDTH.saturating_sub(left)
            } else {
                ((free * aspect) / sum).round() as u32
            };
            tiles.push(ChatAlbumTile {
                left,
                top,
                width,
                height,
            });
            left = left.saturating_add(width + ALBUM_GAP);
        }
        top = top.saturating_add(height + ALBUM_GAP);
        start += count;
    }
    ChatAlbumBox {
        width: ALBUM_WIDTH,
        height: top.saturating_sub(ALBUM_GAP),
        tiles,
    }
}

fn three(sizes: &[(u32, u32)]) -> ChatAlbumBox {
    let (w, h) = sizes[0];
    let first = ratio(w, h, 0.5, 2.4);
    if first >= 1.2 {
        return rows(sizes, &[1, 2]);
    }
    let big = (f64::from(ALBUM_WIDTH) * 0.64).round() as u32;
    let side = ALBUM_WIDTH - big - ALBUM_GAP;
    let height = (f64::from(big) / first).clamp(220.0, 340.0).round() as u32;
    let top_half = (height - ALBUM_GAP) / 2;
    let bot_half = height - ALBUM_GAP - top_half;
    ChatAlbumBox {
        width: ALBUM_WIDTH,
        height,
        tiles: vec![
            ChatAlbumTile {
                left: 0,
                top: 0,
                width: big,
                height,
            },
            ChatAlbumTile {
                left: big + ALBUM_GAP,
                top: 0,
                width: side,
                height: top_half,
            },
            ChatAlbumTile {
                left: big + ALBUM_GAP,
                top: top_half + ALBUM_GAP,
                width: side,
                height: bot_half,
            },
        ],
    }
}

fn pattern_for(count: usize) -> Vec<usize> {
    match count {
        2 => vec![2],
        4 => vec![2, 2],
        5 => vec![2, 3],
        6 => vec![3, 3],
        7 => vec![3, 4],
        8 => vec![4, 4],
        9 => vec![3, 3, 3],
        10 => vec![3, 3, 4],
        _ => {
            let mut out = Vec::new();
            let mut left = count;
            while left > 0 {
                let take = if left == 4 { 2 } else { left.min(3) };
                out.push(take);
                left -= take;
            }
            out
        }
    }
}

pub fn album_layout(sizes: &[(u32, u32)]) -> ChatAlbumBox {
    match sizes.len() {
        0 => ChatAlbumBox {
            width: ALBUM_WIDTH,
            height: 0,
            tiles: Vec::new(),
        },
        1 => single(sizes[0].0, sizes[0].1),
        3 => three(sizes),
        n => rows(sizes, &pattern_for(n)),
    }
}

#[cfg(test)]
mod tests {
    use super::{ALBUM_GAP, ALBUM_WIDTH, album_layout};

    #[test]
    fn single_clamps_tall_and_wide() {
        let wide = album_layout(&[(1600, 400)]);
        assert_eq!(wide.width, ALBUM_WIDTH);
        assert_eq!(wide.height, 158);
        assert_eq!(wide.tiles.len(), 1);

        let tall = album_layout(&[(300, 1200)]);
        assert_eq!(tall.height, 420);
        assert_eq!(tall.width, 210);
    }

    #[test]
    fn three_picks_rows_for_landscape_and_big_left_for_portrait() {
        let land = album_layout(&[(1200, 800), (800, 800), (800, 800)]);
        assert_eq!(land.tiles[0].width, ALBUM_WIDTH);
        assert_eq!(land.tiles[1].top, land.tiles[2].top);

        let port = album_layout(&[(600, 900), (800, 800), (800, 800)]);
        assert_eq!(port.tiles[0].left, 0);
        assert_eq!(port.tiles[0].height, port.height);
        assert_eq!(
            port.tiles[1].height + port.tiles[2].height + ALBUM_GAP,
            port.height
        );
    }

    #[test]
    fn multi_tile_rows_fill_album_width() {
        for n in [2, 4, 5, 6, 7, 8, 9, 10, 12] {
            let sizes = vec![(400, 300); n];
            let box_ = album_layout(&sizes);
            assert_eq!(box_.width, ALBUM_WIDTH);
            assert_eq!(box_.tiles.len(), n);
            assert!(box_.height > 0);
        }
    }
}
