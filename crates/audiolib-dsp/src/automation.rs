// crates/audiolib-dsp/src/automation.rs
//! Policy for continuous lanes, stepped controls and delay-changing offline switches.
use super::*;
use anyhow::Context;

impl Param {
    /// Automation policy at the default phase mode. Linear EQ coefficients also require a rebuild.
    pub fn policy(&self) -> &'static str {
        if self.structural {
            "offline_step"
        } else if !self.choices.is_empty() {
            "step"
        } else if self.name.ends_with("frequency_hz") {
            "log"
        } else {
            "continuous"
        }
    }
    pub(super) fn points(&self, v: &Value, rate: u32) -> Result<Vec<Point>> {
        let items = v.as_array().context("expected array of points")?;
        ensure!(!items.is_empty(), "empty lane");
        let mut points = Vec::<Point>::with_capacity(items.len());
        for data in items {
            let mut item = data.clone();
            if !self.choices.is_empty() {
                let val = &item["value"];
                let idx = if let Some(s) = val.as_str() {
                    Some(
                        self.choices
                            .iter()
                            .position(|x| *x == s)
                            .context("unknown choice")?,
                    )
                } else {
                    val.as_bool()
                        .filter(|_| self.choices.len() == 2)
                        .map(usize::from)
                };
                if let Some(x) = idx {
                    item["value"] = Value::from(x);
                }
            }
            if self.structural || !self.choices.is_empty() {
                let map = item.as_object_mut().context("invalid keyframe")?;
                ensure!(
                    map.entry("shape").or_insert_with(|| Value::from("step")) == "step",
                    "use step for {}",
                    self.name
                );
            }
            let point: Point = serde_json::from_value(item)?;
            ensure!(
                self.valid(point.value, rate)
                    && points.last().is_none_or(|p| p.frame < point.frame),
                "out of range or unordered {}",
                self.name
            );
            points.push(point);
        }
        Ok(points)
    }
}
impl Settings {
    fn linear_filter(&self) -> bool {
        matches!(self.kind.as_str(), "eq" | "filter")
            && (self.get("phase") == 1.
                || self.automation.iter().any(|(i, p)| {
                    self.specs[*i].name == "phase" && p.iter().any(|pt| pt.value == 1.)
                }))
    }
    fn rebuild(&self, i: usize) -> bool {
        self.specs[i].structural || (i >= 5 && self.linear_filter())
    }
    /// Effective lane policy including filters configured for linear phase.
    pub fn automation_policy(&self, i: usize) -> &'static str {
        if self.rebuild(i) {
            "offline_step"
        } else {
            self.specs[i].policy()
        }
    }
    /// Whether an external signal must be provided at any point on this timeline.
    pub fn needs_key(&self) -> bool {
        self.get("sidechain") != 0.
            || self.automation.iter().any(|(i, p)| {
                self.specs[*i].name == "sidechain" && p.iter().any(|pt| pt.value != 0.)
            })
    }
    /// True for schedules that cannot mutate an already allocated host processor.
    pub fn has_switches(&self) -> bool {
        self.automation.iter().any(|(i, _)| self.rebuild(*i))
    }
    /// Build each distinct switch time atomically, checking simultaneous crossover
    /// and band-count changes together. The renderer processes one variant at a time.
    pub fn passes(&self, rate: u32) -> Result<Vec<(u64, Self)>> {
        let mut changes = std::collections::BTreeMap::<u64, Vec<(usize, f64)>>::new();
        changes.entry(0).or_default();
        for (i, lane) in &self.automation {
            if !self.rebuild(*i) {
                continue;
            }
            for p in lane {
                ensure!(
                    matches!(p.shape, Shape::Step),
                    "use step for structural or linear-phase {}",
                    self.specs[*i].name
                );
                changes.entry(p.frame).or_default().push((*i, p.value));
                ensure!(changes.len() <= 16, "at most 16 offline states per effect");
            }
        }
        let mut state = self.clone();
        state.automation.retain(|(i, _)| !self.rebuild(*i));
        let mut prev = None;
        let mut result = Vec::new();
        for (frame, updates) in changes {
            if let Some(t) = prev {
                ensure!(
                    t == 0 || frame - t >= u64::from(rate) / 200,
                    "space structural changes at least 5 ms apart"
                );
            }
            for (i, value) in updates {
                state.values[i] = value;
            }
            state.validate(rate)?;
            result.push((frame, state.clone()));
            prev = Some(frame);
        }
        Ok(result)
    }
}
