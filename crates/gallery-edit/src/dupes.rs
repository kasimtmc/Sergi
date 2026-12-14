//! Duplicates: a picture's 64-bit difference hash (dHash: is each pixel of a 9 × 8 grey copy lighter than the one on
//! its right), and the groups of pictures whose hashes differ in only a few bits (the same photo saved again, sent
//! back by a messenger, resized, lightly recompressed).

use image::RgbaImage;

/// Hashes this many bits apart or fewer are the same picture.
pub const SAME: u32 = 6;

/// The picture's difference hash.
pub fn dhash(img: &RgbaImage) -> u64 {
    let grey = image::imageops::grayscale(img);
    let small = image::imageops::resize(&grey, 9, 8, image::imageops::FilterType::Triangle);
    let mut h = 0u64;
    for y in 0..8 {
        for x in 0..8 {
            let brighter = small.get_pixel(x, y)[0] > small.get_pixel(x + 1, y)[0];
            h = (h << 1) | brighter as u64;
        }
    }
    h
}

/// The groups (two or more) of `hashes` (id, hash) at most `max` bits apart, each in the order given, the groups in
/// the order of their first.
pub fn groups(hashes: &[(i64, u64)], max: u32) -> Vec<Vec<i64>> {
    // (each joined to the first of its group: a union–find over the near pairs)
    let n = hashes.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    for i in 0..n {
        for j in i + 1..n {
            if (hashes[i].1 ^ hashes[j].1).count_ones() <= max {
                let (a, b) = (root(&mut parent, i), root(&mut parent, j));
                if a != b {
                    parent[a.max(b)] = a.min(b);
                }
            }
        }
    }
    let mut by_root: Vec<Vec<i64>> = vec![Vec::new(); n];
    for i in 0..n {
        let r = root(&mut parent, i);
        by_root[r].push(hashes[i].0);
    }
    by_root.into_iter().filter(|g| g.len() > 1).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, imageops};

    fn picture(seed: u32) -> RgbaImage {
        // (blocks of a light from a hash of where they are: large shapes, as a photo's)
        RgbaImage::from_fn(300, 200, |x, y| {
            let mut k = (x / 25) * 7919 + (y / 25) * 104_729 + seed * 1_299_709;
            k ^= k >> 13;
            k = k.wrapping_mul(0x5bd1_e995);
            k ^= k >> 15;
            let w = (k % 256) as u8;
            Rgba([w, w / 2 + 40, 255 - w, 255])
        })
    }

    #[test]
    fn a_resized_or_slightly_changed_copy_has_nearly_the_same_hash() {
        let a = picture(1);
        let smaller = imageops::resize(&a, 150, 100, imageops::FilterType::Triangle);
        let mut brighter = a.clone();
        for p in brighter.pixels_mut() {
            p[0] = p[0].saturating_add(6);
            p[1] = p[1].saturating_add(6);
            p[2] = p[2].saturating_add(6);
        }
        let h = dhash(&a);
        assert!((h ^ dhash(&smaller)).count_ones() <= SAME);
        assert!((h ^ dhash(&brighter)).count_ones() <= SAME);
        // another picture: far
        assert!((h ^ dhash(&picture(2))).count_ones() > 20);
    }

    #[test]
    fn near_hashes_make_groups_of_two_or_more() {
        let hashes = [(1, 0b0000), (2, 0xFFFF_0000), (3, 0b0011), (4, 0xFFFF_0001), (5, 0xF0F0_F0F0_F0F0_F0F0), (6, 0b0111_1111_1111)];
        // 1 and 3 are 2 bits apart; 2 and 4 one; 6 is 11 from 1 but 9 from 3: alone at 6
        assert_eq!(groups(&hashes, SAME), vec![vec![1, 3], vec![2, 4]]);
        // a chain: 1–3 and 3–6 near enough at 9
        assert_eq!(groups(&hashes, 9), vec![vec![1, 3, 6], vec![2, 4]]);
    }
}
