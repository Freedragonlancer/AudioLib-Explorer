// crates/audiolib-db/src/timbre/constellation.rs
//! Bounded, deterministic PCA on the centered cosine Gram matrix of the displayed matches.
use super::*;
use audiolib_core::style::{self as api, Map, Node};

fn stale() -> Error {
    Error::Validation("Refresh the timbre results / 请重新检索音色".into())
}
impl Index {
    /// Revalidate every range and project only the current result set. Never expose the bank.
    pub fn timbre_map(
        &self,
        db: &dyn DataProvider,
        q: &api::MapRequest,
        open: impl Fn(&Source) -> Result<File>,
        cancel: &AtomicBool,
    ) -> Result<Map> {
        if !(1..=timbre::MAX_HITS).contains(&q.points.len()) {
            return Err(stale());
        }
        let mut c = if let Some(id) = &q.model {
            api::check_model(id)?;
            self.style_reader()?
        } else {
            self.read_connection()?
        };
        let tx = c.transaction().map_err(db_error)?;
        let mut vectors = vec![];
        for p in &q.points {
            if cancel.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            let (key, mtime, mut v): (String, i64, Vec<f64>) = if q.model.is_some() {
                let entry = style::indexed(&tx, p.id)?.ok_or_else(stale)?;
                let v = entry
                    .vector(p.range)
                    .ok_or_else(stale)?
                    .0
                    .iter()
                    .copied()
                    .map(f64::from)
                    .collect();
                (entry.key, entry.mtime, v)
            } else {
                let (key, mtime, frames, h, t) = tx
                    .query_row(
                        "SELECT stamp,mtime,frames,heads,tails FROM sounds WHERE id=?1",
                        [p.id],
                        |r| {
                            Ok((
                                r.get(0)?,
                                r.get(1)?,
                                r.get::<_, i64>(2)?,
                                r.get::<_, Vec<u8>>(3)?,
                                r.get::<_, Vec<u8>>(4)?,
                            ))
                        },
                    )
                    .optional()
                    .map_err(db_error)?
                    .ok_or_else(stale)?;
                let e = codec::decode(&h, &t, frames.try_into().map_err(|_| stale())?)?
                    .into_iter()
                    .find(|e| e.event.range == p.range)
                    .ok_or_else(stale)?;
                (
                    key,
                    mtime,
                    e.event.feature.values.into_iter().map(f64::from).collect(),
                )
            };
            if key != p.stamp {
                return Err(stale());
            }
            style::verified_file(db, p.id, &p.stamp, Some(mtime), &open)?;
            let norm = dot(&v, &v).sqrt().max(1e-9);
            for x in &mut v {
                *x /= norm;
            }
            vectors.push(v);
        }
        let map = project(&vectors);
        map.validate(vectors.len())?;
        Ok(map)
    }
}
fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
fn project(v: &[Vec<f64>]) -> Map {
    let n = v.len();
    let mut gram: Vec<Vec<_>> = v
        .iter()
        .map(|x| v.iter().map(|y| dot(x, y)).collect())
        .collect();
    let mut nodes: Vec<_> = gram
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let mut neighbors: Vec<_> = (0..n).filter(|&j| j != i).collect();
            neighbors.sort_by(|&a, &b| row[b].total_cmp(&row[a]));
            neighbors.truncate(4);
            Node {
                xyz: [0.; 3],
                neighbors,
            }
        })
        .collect();
    let means: Vec<_> = gram
        .iter()
        .map(|r| r.iter().sum::<f64>() / n as f64)
        .collect();
    let center = means.iter().sum::<f64>() / n as f64;
    for (i, row) in gram.iter_mut().enumerate() {
        for (j, x) in row.iter_mut().enumerate() {
            *x += center - means[i] - means[j];
        }
    }
    for axis in 0..3 {
        let mut a: Vec<_> = (0..n)
            .map(|i| (((i + 1) * (axis + 1)) as f64 * 1.713).sin())
            .collect();
        for _ in 0..48 {
            let b: Vec<_> = gram.iter().map(|r| dot(r, &a)).collect();
            let norm = dot(&b, &b).sqrt();
            if norm < 1e-10 {
                break;
            }
            for (x, y) in a.iter_mut().zip(b) {
                *x = y / norm;
            }
        }
        let lambda: f64 = gram.iter().zip(&a).map(|(r, x)| x * dot(r, &a)).sum();
        if lambda < 1e-9 {
            break;
        }
        for (i, row) in gram.iter_mut().enumerate() {
            nodes[i].xyz[axis] = (a[i] * lambda.sqrt()) as f32;
            for (j, x) in row.iter_mut().enumerate() {
                *x -= lambda * a[i] * a[j];
            }
        }
    }
    let radius = nodes
        .iter()
        .map(|p| p.xyz.iter().map(|x| x * x).sum::<f32>().sqrt())
        .fold(1e-6f32, f32::max);
    for node in &mut nodes {
        node.xyz = node.xyz.map(|x| x / radius);
    }
    Map { nodes }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stable_neighbors_and_degenerate_maps() {
        for n in [1, 2, 100] {
            project(&vec![vec![1.]; n]).validate(n).unwrap();
        }
        let v = [vec![1., 0.], vec![0., 1.], vec![0.8, 0.6], vec![-1., 0.]];
        let a = project(&v);
        a.validate(4).unwrap();
        assert_eq!(a.nodes[0].neighbors[0], 2);
        assert_eq!(a.nodes[1].xyz, project(&v).nodes[1].xyz);
        assert_ne!(a.nodes[0].xyz, a.nodes[1].xyz);
    }
}
