//! Score a complete outing, including both traversals of every shared section.
use super::*;
use crate::extract::Shape;
use crate::facts::{
    geometry::{around, Grid, Line},
    ridge, shares, Kind,
};
use planner_router::model::Surface;

pub(super) struct Survey<'a> {
    pub graph: &'a Graph,
    pub places: &'a Places,
    pub owners: &'a HashMap<i64, Vec<i64>>,
    pub extract: &'a Extract,
    pub landmarks: Grid,
    pub forest: HashMap<i64, bool>,
}

fn retrace_limit(length: f64, relief: f64) -> f64 {
    let alpine = ((relief - 150.) / 650.).clamp(0., 1.);
    (length * (0.08 + 0.24 * alpine)).min(600. + 2600. * alpine)
}

fn pavement(up: f64, down: f64, level: f64) -> f64 {
    up + 1.5 * down + 0.1 * level.min(250.) + 0.5 * (level - 250.).max(0.)
}

fn locality(t: &Tags) -> bool {
    matches!(tag(t, "place"), "town" | "village" | "hamlet")
}

pub(super) fn landmarks(extract: &Extract) -> Grid {
    Grid::new(
        1000.,
        extract.objects.iter().enumerate().filter_map(|(i, o)| {
            let Shape::Point(p) = o.shape else { return None };
            let t = &o.tags;
            (!tag(t, "name").is_empty()
                && (locality(t) || t.contains("natural", "saddle") || t.contains("tourism", "viewpoint")))
            .then_some(([p, p], i as u32))
        }),
    )
}

impl Survey<'_> {
    fn town(&self, start: P) -> Option<&str> {
        self.landmarks
            .items([around(&[start], 12_000.)])
            .into_iter()
            .filter_map(|i| {
                let o = &self.extract.objects[i as usize];
                let Shape::Point(p) = o.shape else { return None };
                locality(&o.tags).then(|| (distance(p, start) as u32, tag(&o.tags, "name")))
            })
            .min()
            .map(|(_, name)| name)
    }

    fn goals(&self, line: &[P], length: f64) -> Vec<(u8, String, String, &str)> {
        let mut goals = vec![];
        let margin = 900_f64.min(length * 0.18);
        let mut d = 0.;
        let mut middle = vec![];
        for w in line.windows(2) {
            d += distance(w[0], w[1]);
            if (margin..length - margin).contains(&d) {
                middle.push(w[1]);
            }
        }
        if middle.len() < 2 {
            return goals;
        }
        let route = Line::new(&middle);
        for place in self.places.near(&middle, 42.) {
            let Some(name) = place.name.as_deref().filter(|s| !s.trim().is_empty()) else { continue };
            let order = match place.kind {
                Kind::Peak => 0,
                Kind::Lake => 1,
                Kind::Waterfall => 2,
                Kind::Hut => 5,
                _ => continue,
            };
            if place.distance(&route, 42.) <= if order == 1 { 42. } else { 24. } {
                goals.push((order, place.kind.name().to_owned(), place.id.to_string(), name));
            }
        }
        for i in self.landmarks.items([around(&middle, 24.)]) {
            let o = &self.extract.objects[i as usize];
            let Shape::Point(p) = o.shape else { continue };
            if locality(&o.tags) || route.to_point(p) > 24. {
                continue;
            }
            let (priority, kind) = if o.tags.contains("natural", "saddle") { (3, "pass") } else { (4, "viewpoint") };
            goals.push((priority, kind.to_owned(), o.id.to_string(), tag(&o.tags, "name")));
        }
        goals.sort_unstable();
        goals
    }

    pub fn measure(
        &self,
        start: &Start,
        mut path: Vec<i64>,
        height: &mut impl FnMut(P) -> Result<Option<f64>, String>,
    ) -> Result<Option<Candidate>, String> {
        let graph = self.graph;
        let mut line: Vec<_> = path.iter().map(|id| graph.points[id]).collect();
        let length = shape::length(&line);
        let gap = start.path.len() - 1;
        let edges = path[gap..path.len() - gap].windows(2).map(|p| graph.edge(p[0], p[1]));
        let mut common = self.owners[&edges.clone().next().unwrap().way].clone();
        let mut relations = BTreeSet::new();
        let mut road = 0.;
        for e in edges {
            let ids = &self.owners[&e.way];
            common.retain(|id| ids.contains(id));
            relations.extend(ids.iter().copied());
            if e.road {
                road += e.metres;
            }
        }
        if !common.is_empty() || road > 450_f64.min(0.07 * length) {
            return Ok(None);
        }
        let samples = shares::samples(&line, length);
        let Some(mut heights) = samples.iter().map(|&p| height(p)).collect::<Result<Option<Vec<_>>, _>>()? else {
            return Ok(None);
        };
        let low = heights.iter().copied().fold(f64::INFINITY, f64::min);
        let high = heights.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let relief = high - low;
        let mut visited = HashSet::new();
        let mut shared = 0.;
        for w in path.windows(2) {
            if !visited.insert((w[0].min(w[1]), w[0].max(w[1]))) {
                shared += 2. * distance(graph.points[&w[0]], graph.points[&w[1]]);
            }
        }
        if shared > retrace_limit(length, relief) {
            return Ok(None);
        }
        let mut gain = 0.;
        let mut base = heights[0];
        for &h in &heights {
            if (h - base).abs() >= 6. {
                gain += (h - base).max(0.);
                base = h;
            }
        }
        if gain > 1800. {
            return Ok(None);
        }
        let slopes = heights.windows(6).map(|w| w[5] - w[0]);
        if -slopes.clone().fold(0., f64::min) > slopes.fold(0., f64::max) {
            path.reverse();
            line.reverse();
            heights.reverse();
        }
        let (mut up, mut down, mut level, mut unknown) = (0., 0., 0., 2. * start.gap);
        let (mut forest, mut woods, mut high_open, mut alpine) = (0., 0., 0., 0.);
        let mut experiences = vec![];
        let mut d = start.gap;
        for w in path[gap..path.len() - gap].windows(2) {
            let edge = graph.edge(w[0], w[1]);
            let m = edge.metres;
            let i = ((d + m / 2.) / shares::SAMPLE_M).round() as usize;
            d += m;
            let h = heights[i];
            let slope = heights[(i + 1).min(heights.len() - 1)] - heights[i.saturating_sub(1)];
            match edge.surface {
                Surface::Paved if slope > 10. => up += m,
                Surface::Paved if slope < -10. => down += m,
                Surface::Paved => level += m,
                Surface::Unknown => unknown += m,
                _ => {}
            }
            let cover = self.forest.get(&w[0]);
            if cover == Some(&true) {
                forest += m;
                woods += m
            } else {
                woods = 0.
            }
            if h >= 1600. && cover == Some(&false) && edge.surface != Surface::Paved {
                high_open += m
            } else {
                high_open = 0.
            }
            if edge.alpine {
                alpine += m
            } else {
                alpine = 0.
            }
            if alpine >= 500. {
                experiences.push(("alpine", "Alpine trails"));
            }
            if high_open >= 1400. {
                experiences.push(("open", "High trails"));
            }
            if woods >= 1800. {
                experiences.push(("forest", "Forest paths"));
            }
        }
        if up + down + level > 0.38 * length {
            return Ok(None);
        }
        experiences.retain(|(kind, _)| *kind != "forest" || forest > 0.65 * length);
        if samples.iter().filter(|&&p| self.places.by_water(p, 45.)).count() * 3 > samples.len() {
            experiences.push(("shore", "Waterside trails"));
        }
        if high > 1200. {
            let (ridge, _) = ridge::measure(&line, length, height)?;
            if ridge.longest >= 600 && ridge.metres >= 1000 {
                experiences.push(("ridge", "Ridge walk"));
            }
        }
        experiences.sort_unstable();
        experiences.dedup();
        let mut goals = self.goals(&line, length);
        if relief < 250. {
            goals.retain(|g| g.1 != "hut");
        }
        let town = self.town(line[0]).or_else(|| start.label.split_once(" · ").map(|p| p.1));
        let (kind, objective, name) = if let Some((_, kind, id, name)) = goals.first() {
            let other = goals
                .iter()
                .skip(1)
                .find(|g| g.1 != *kind && g.3 != *name && name.chars().count() + g.3.chars().count() <= 35);
            let title = match (other, town) {
                (Some(g), _) => format!("{name} and {}", g.3),
                (_, Some(t)) if !name.contains(t) => format!("{name} near {t}"),
                _ => format!("{name} loop"),
            };
            (kind.as_str(), id.clone(), title)
        } else if let (Some(&(kind, label)), Some(town)) = (experiences.first(), town) {
            (kind, format!("{kind}:{town}"), format!("{label} near {town}"))
        } else {
            return Ok(None);
        };
        let distinct = goals.iter().map(|g| &g.1).collect::<HashSet<_>>().len() + experiences.len();
        let score = 1.
            - (pavement(up, down, level) + 0.23 * unknown + shared) / length
            - 0.25 * (heights[0] - low) / relief.max(100.)
            - start.gap / 1000.
            + 0.12 * (distinct.min(3) - 1) as f64
            + if matches!(kind, "peak" | "lake") { 0.06 } else { 0. }
            + match start.access {
                Access::Bus | Access::Valley => 0.,
                Access::Lift => 0.20,
                _ => 0.08,
            };
        if score < 0.32 {
            return Ok(None);
        }
        let mut description = String::new();
        if start.gap > 0. {
            description.push_str(&format!("Includes {:.0} m of access walking each way. ", start.gap));
        }
        description.push_str(if start.access == Access::Lift {
            "Check lift service before setting out."
        } else {
            "Check access and conditions before setting out."
        });
        let made = json!({"start":start.label,"access":start.id.to_string(),"objective":objective,"relations":relations,
            "unknown":(100.*unknown/length).round() as u32});
        let id = identity(&path);
        let header = json!({"id":id,"kind":"hiking","name":name,"rank":0,"description":description,"made":made});
        Ok(Some(Candidate {
            id,
            header: header.as_object().unwrap().clone(),
            line,
            score,
            kind: kind.into(),
            objective,
            length,
            gain,
            start: start.id,
        }))
    }
}

#[test]
fn shared_terrain_and_paving() {
    assert!(retrace_limit(10000., 800.) > 2000.);
    assert!(retrace_limit(10000., 100.) < 700.);
    assert!(pavement(0., 0., 200.) < pavement(200., 0., 0.));
    assert!(pavement(200., 0., 0.) < pavement(0., 200., 0.));
}
