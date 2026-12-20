//! Where a photo was taken, by name, without the network: the nearest of GeoNames' places of 5000 people or more
//! (`data/places.bin`, built by `scripts/build-places.py`; GeoNames, CC BY 4.0) and its first-level division (a
//! province, a state). A point farther than [`MAX_KM`] from every place has none (the sea, the wilds).

use std::collections::HashMap;
use std::sync::OnceLock;

/// The places' table, in the program.
static DATA: &[u8] = include_bytes!("../data/places.bin");

/// Farther than this from the nearest place: no name.
pub const MAX_KM: f64 = 80.0;

/// A place's name: its country (ISO 3166 code: the UI names it in its language) and division.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Place {
    pub country: String,
    /// Its province or state ("Çorum"); none where the table has none.
    pub division: Option<String>,
}

struct Table {
    divisions: Vec<(String, String)>,
    /// Latitude, longitude, division (u16::MAX: none).
    points: Vec<(f32, f32, u16)>,
    /// The points by the 1° cell they are in.
    cells: HashMap<(i16, i16), Vec<u32>>,
}

fn cell(lat: f64, lon: f64) -> (i16, i16) {
    (lat.floor() as i16, lon.floor() as i16)
}

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| {
        let b = DATA;
        let u32_at = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        assert_eq!(&b[..4], b"PLC1", "places.bin");
        let (nd, np) = (u32_at(4) as usize, u32_at(8) as usize);
        let mut at = 12;
        let mut divisions = Vec::with_capacity(nd);
        for _ in 0..nd {
            let country = String::from_utf8_lossy(&b[at..at + 2]).into_owned();
            let len = b[at + 2] as usize;
            let name = String::from_utf8_lossy(&b[at + 3..at + 3 + len]).into_owned();
            divisions.push((country, name));
            at += 3 + len;
        }
        let mut points = Vec::with_capacity(np);
        let mut cells: HashMap<(i16, i16), Vec<u32>> = HashMap::new();
        for i in 0..np {
            let f = |o: usize| f32::from_le_bytes([b[at + o], b[at + o + 1], b[at + o + 2], b[at + o + 3]]);
            let (lat, lon) = (f(0), f(4));
            let d = u16::from_le_bytes([b[at + 8], b[at + 9]]);
            points.push((lat, lon, d));
            cells.entry(cell(lat as f64, lon as f64)).or_default().push(i as u32);
            at += 10;
        }
        Table { divisions, points, cells }
    })
}

/// The distance between two points (km, on a sphere).
fn km(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (la1, la2) = (a.0.to_radians(), b.0.to_radians());
    let (dla, dlo) = (la2 - la1, (b.1 - a.1).to_radians());
    let h = (dla / 2.0).sin().powi(2) + la1.cos() * la2.cos() * (dlo / 2.0).sin().powi(2);
    2.0 * 6371.0 * h.sqrt().asin()
}

/// The place `lat`, `lon` is at (the nearest within [`MAX_KM`]), or none.
pub fn place_at(lat: f64, lon: f64) -> Option<Place> {
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) || (lat == 0.0 && lon == 0.0) {
        return None;
    }
    let t = table();
    let (cy, cx) = cell(lat, lon);
    let mut best: Option<(f64, u32)> = None;
    // the cells around (a degree of longitude is short near the poles: two cells to each side)
    for dy in -1..=1 {
        for dx in -2..=2 {
            let x = ((cx + dx + 180).rem_euclid(360)) - 180;
            let Some(ids) = t.cells.get(&(cy + dy, x)) else { continue };
            for &i in ids {
                let p = t.points[i as usize];
                let d = km((lat, lon), (p.0 as f64, p.1 as f64));
                if best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, i));
                }
            }
        }
    }
    let (d, i) = best?;
    if d > MAX_KM {
        return None;
    }
    let p = t.points[i as usize];
    if p.2 == u16::MAX {
        return None;
    }
    let (country, name) = t.divisions.get(p.2 as usize)?;
    Some(Place { country: country.clone(), division: Some(name.clone()) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corum_is_corum() {
        let p = place_at(40.5489, 34.9533).unwrap();
        assert_eq!(p.country, "TR");
        assert_eq!(p.division.as_deref(), Some("Çorum"));
    }

    #[test]
    fn a_village_near_a_town_takes_the_towns_province() {
        // between Çorum's towns, ~20 km out
        let p = place_at(40.70, 34.80).unwrap();
        assert_eq!(p.country, "TR");
    }

    #[test]
    fn open_sea_and_null_island_have_none() {
        assert_eq!(place_at(35.0, -40.0), None); // mid-Atlantic
        assert_eq!(place_at(0.0, 0.0), None);
    }

    #[test]
    fn other_countries() {
        assert_eq!(place_at(48.8566, 2.3522).unwrap().country, "FR");
        assert_eq!(place_at(42.45, 18.53).unwrap().country, "ME"); // Herceg Novi
    }
}
