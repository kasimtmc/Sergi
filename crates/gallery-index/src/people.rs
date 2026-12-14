//! People: faces' vectors (SFace's, of length 1) grouped into the people they are.

/// A face joins a person whose faces' mean is at least this close (cosine; SFace's own line for one person is 0.363,
/// a mean is a little closer to each of its faces than they are to each other).
pub const SAME: f32 = 0.40;
/// A person is someone seen in at least this many faces.
pub const MIN_FACES: usize = 3;

/// The people among `faces` (each a face's vector): each a list of indexes into `faces`, the most seen first. Each
/// face joins the closest person if close enough, else starts one; people close to each other are then joined; those
/// seen too few times are left out.
pub fn people(faces: &[Vec<f32>]) -> Vec<Vec<usize>> {
    fn dot(a: &[f32], b: &[f32]) -> f32 {
        a.iter().zip(b).map(|(x, y)| x * y).sum()
    }
    fn unit(v: &[f32]) -> Vec<f32> {
        let n = v.iter().map(|a| a * a).sum::<f32>().sqrt().max(1e-12);
        v.iter().map(|a| a / n).collect()
    }
    // (each person: their faces' sum, its unit direction, their faces)
    let mut groups: Vec<(Vec<f32>, Vec<f32>, Vec<usize>)> = Vec::new();
    for (i, f) in faces.iter().enumerate() {
        let best = groups.iter().enumerate().map(|(g, (_, mean, _))| (g, dot(mean, f))).max_by(|a, b| a.1.total_cmp(&b.1));
        match best {
            Some((g, c)) if c >= SAME => {
                let (sum, mean, list) = &mut groups[g];
                for (s, v) in sum.iter_mut().zip(f) {
                    *s += v;
                }
                *mean = unit(sum);
                list.push(i);
            }
            _ => groups.push((f.clone(), unit(f), vec![i])),
        }
    }
    // people found twice (their faces split early on) joined
    let mut a = 0;
    while a < groups.len() {
        let mut b = a + 1;
        while b < groups.len() {
            if dot(&groups[a].1, &groups[b].1) >= SAME {
                let (sum, _, list) = groups.swap_remove(b);
                let g = &mut groups[a];
                for (s, v) in g.0.iter_mut().zip(&sum) {
                    *s += v;
                }
                g.1 = unit(&g.0);
                g.2.extend(list);
                // (its mean moved: the others looked at again)
                b = a + 1;
            } else {
                b += 1;
            }
        }
        a += 1;
    }
    let mut out: Vec<Vec<usize>> = groups.into_iter().map(|g| g.2).filter(|l| l.len() >= MIN_FACES).collect();
    for l in &mut out {
        l.sort_unstable();
    }
    out.sort_by(|a, b| b.len().cmp(&a.len()).then(a[0].cmp(&b[0])));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A random unit vector (a seed's).
    fn unit(seed: u64) -> Vec<f32> {
        let mut x = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        let v: Vec<f32> = (0..128)
            .map(|_| {
                x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                ((x >> 33) as f32 / (1u64 << 31) as f32) - 0.5
            })
            .collect();
        let n = v.iter().map(|a| a * a).sum::<f32>().sqrt();
        v.into_iter().map(|a| a / n).collect()
    }

    /// `base` moved towards some noise: a face of the same person.
    fn near(base: &[f32], seed: u64) -> Vec<f32> {
        let noise = unit(seed);
        let v: Vec<f32> = base.iter().zip(&noise).map(|(b, n)| b + 0.9 * n).collect();
        let n = v.iter().map(|a| a * a).sum::<f32>().sqrt();
        v.into_iter().map(|a| a / n).collect()
    }

    #[test]
    fn faces_are_grouped_into_people_the_most_seen_first() {
        let (a, b, c) = (unit(1), unit(2), unit(3));
        let mut faces = Vec::new();
        // b 4 times, a 6 times, c twice, mixed
        for i in 0..6 {
            faces.push(near(&a, 100 + i));
            if i < 4 {
                faces.push(near(&b, 200 + i));
            }
            if i < 2 {
                faces.push(near(&c, 300 + i));
            }
        }
        let p = people(&faces);
        assert_eq!(p.len(), 2, "{p:?}");
        let is = |list: &[usize], base: &[f32]| list.iter().all(|&i| faces[i].iter().zip(base).map(|(x, y)| x * y).sum::<f32>() > 0.5);
        assert_eq!(p[0].len(), 6);
        assert!(is(&p[0], &a));
        assert_eq!(p[1].len(), 4);
        assert!(is(&p[1], &b));
        assert!(people(&[]).is_empty());
    }
}
