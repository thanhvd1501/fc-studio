//! Pre-comp dependency evaluation and timeline culling.
//!
//! The evaluator resolves the pre-composition dependency graph of a project
//! into a flat, deterministic draw order and answers two questions the render
//! graph needs every frame: which layers are alive at the current time, and
//! which compositions must be evaluated before the main composition.

use std::collections::{HashMap, HashSet, VecDeque};

use project_schema::{AppError, Composition, CompositionRole, Layer, LayerKind, Project};

/// The result of resolving a project's pre-comp graph.
#[derive(Debug, Clone, PartialEq)]
pub struct CompGraph {
    /// Compositions ordered so that every pre-comp precedes its consumers.
    pub evaluation_order: Vec<String>,
    /// Pre-comp ids referenced by each composition.
    pub dependencies: HashMap<String, Vec<String>>,
}

/// The layers of one composition that are alive at a given time.
#[derive(Debug, Clone, PartialEq)]
pub struct ActiveLayer<'a> {
    pub layer: &'a Layer,
    pub composition_id: &'a str,
}

/// Resolve the pre-comp DAG of a project.
///
/// The evaluation order is a deterministic post-order DFS over the dependency
/// graph, so the same project always yields the same order. Cycles are
/// rejected instead of silently producing an unstable order.
pub fn evaluate_comp_graph(project: &Project) -> Result<CompGraph, AppError> {
    let by_id: HashMap<&str, &Composition> = project
        .compositions
        .iter()
        .map(|composition| (composition.id.as_str(), composition))
        .collect();

    for composition in &project.compositions {
        for dependency in &composition.pre_composition_ids {
            if !by_id.contains_key(dependency.as_str()) {
                return Err(AppError::validation(format!(
                    "composition '{}' references unknown pre-comp '{}'",
                    composition.id, dependency
                )));
            }
        }
    }

    let mut dependencies: HashMap<String, Vec<String>> = HashMap::new();
    let mut evaluation_order: Vec<String> = Vec::with_capacity(project.compositions.len());
    let mut state: HashMap<&str, VisitState> = HashMap::new();

    for composition in &project.compositions {
        dependencies.insert(
            composition.id.clone(),
            composition.pre_composition_ids.clone(),
        );
    }

    for composition in &project.compositions {
        visit(
            composition.id.as_str(),
            &by_id,
            &mut state,
            &mut evaluation_order,
        )?;
    }

    Ok(CompGraph {
        evaluation_order,
        dependencies,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VisitState {
    Visiting,
    Done,
}

fn visit<'a>(
    id: &str,
    by_id: &HashMap<&'a str, &'a Composition>,
    state: &mut HashMap<&'a str, VisitState>,
    order: &mut Vec<String>,
) -> Result<(), AppError> {
    match state.get(id) {
        Some(VisitState::Done) => return Ok(()),
        Some(VisitState::Visiting) => {
            return Err(AppError::validation(format!(
                "pre-comp dependency cycle detected at composition '{id}'"
            )));
        }
        None => {}
    }
    state.insert(id, VisitState::Visiting);

    let Some(composition) = by_id.get(id) else {
        return Err(AppError::validation(format!(
            "unknown composition '{id}' in pre-comp graph"
        )));
    };
    // Reverse iteration keeps the declared dependency order stable.
    for dependency in composition.pre_composition_ids.iter().rev() {
        visit(dependency.as_str(), by_id, state, order)?;
    }

    state.insert(id, VisitState::Done);
    order.push(id.to_owned());
    Ok(())
}

/// A layer is alive when it is visible and the playhead is inside its range.
///
/// The comparison is inclusive on both ends: `start_ms <= t <= end_ms`.
pub fn layer_is_active(layer: &Layer, time_ms: u32) -> bool {
    layer.visible && layer.start_ms <= time_ms && time_ms <= layer.end_ms
}

/// Collect the layers of a composition that are alive at `time_ms`.
///
/// Layers keep their declaration order, which is the draw order.
pub fn active_layers<'a>(
    composition: &'a Composition,
    time_ms: u32,
) -> Vec<ActiveLayer<'a>> {
    composition
        .layers
        .iter()
        .filter(|layer| layer_is_active(layer, time_ms))
        .map(|layer| ActiveLayer {
            layer,
            composition_id: composition.id.as_str(),
        })
        .collect()
}

/// The pre-comp ids that must be evaluated before the given composition.
pub fn required_pre_comps<'a>(
    graph: &'a CompGraph,
    composition_id: &str,
) -> &'a [String] {
    graph
        .dependencies
        .get(composition_id)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

/// The compositions whose own layer list contains a pre-comp layer.
///
/// These are rendered into the pool and then consumed as a texture by the
/// layer that references them.
pub fn pre_comp_layer_sources(composition: &Composition) -> Vec<(&Layer, &str)> {
    composition
        .layers
        .iter()
        .filter_map(|layer| match layer.kind {
            LayerKind::PreComp => layer.source_id.as_deref().map(|id| (layer, id)),
            _ => None,
        })
        .collect()
}

/// Resolve which pre-comp ids are actually needed for a frame.
///
/// A pre-comp is needed when the layer that references it is alive at
/// `time_ms`. Unreferenced pre-comps are skipped, so an unused pre-comp
/// never costs a texture-pool allocation.
pub fn required_pre_comps_for_frame(
    project: &Project,
    composition_id: &str,
    time_ms: u32,
) -> Result<Vec<String>, AppError> {
    let composition = project
        .compositions
        .iter()
        .find(|composition| composition.id == composition_id)
        .ok_or_else(|| {
            AppError::validation(format!("unknown composition '{composition_id}'"))
        })?;
    let mut needed = Vec::new();
    let mut seen = HashSet::new();
    for (layer, source_id) in pre_comp_layer_sources(composition) {
        if !layer_is_active(layer, time_ms) {
            continue;
        }
        if seen.insert(source_id.to_owned()) {
            needed.push(source_id.to_owned());
        }
    }
    Ok(needed)
}

/// The main composition of a project.
pub fn main_composition<'a>(project: &'a Project) -> Result<&'a Composition, AppError> {
    project
        .compositions
        .iter()
        .find(|composition| composition.id == project.main_composition_id)
        .ok_or_else(|| AppError::validation("project has no main composition"))
}

/// Every pre-comp referenced anywhere in the project, in evaluation order.
pub fn all_pre_comps_in_order(project: &Project) -> Result<Vec<String>, AppError> {
    let graph = evaluate_comp_graph(project)?;
    Ok(graph
        .evaluation_order
        .into_iter()
        .filter(|id| {
            project
                .compositions
                .iter()
                .any(|composition| &composition.id == id && composition.role == CompositionRole::PreComp)
        })
        .collect())
}

/// Topologically sorted pre-comps for a breadth-first walk, used by the
/// renderer to allocate pool textures in dependency order.
pub fn pre_comp_layers(project: &Project, composition_id: &str) -> Result<Vec<(String, String)>, AppError> {
    let composition = project
        .compositions
        .iter()
        .find(|composition| composition.id == composition_id)
        .ok_or_else(|| {
            AppError::validation(format!("unknown composition '{composition_id}'"))
        })?;
    Ok(pre_comp_layer_sources(composition)
        .into_iter()
        .map(|(layer, source_id)| (layer.id.clone(), source_id.to_owned()))
        .collect())
}

/// Breadth-first ordering helper used by the render graph to schedule
/// composition evaluation without recursing per frame.
pub fn dependency_levels(project: &Project) -> Result<Vec<Vec<String>>, AppError> {
    let graph = evaluate_comp_graph(project)?;
    let mut levels: Vec<Vec<String>> = Vec::new();
    let mut remaining: Vec<String> = graph.evaluation_order.clone();
    let mut done: HashSet<String> = HashSet::new();

    while !remaining.is_empty() {
        let mut level = Vec::new();
        let mut next = Vec::new();
        for id in remaining.iter() {
            let ready = graph
                .dependencies
                .get(id)
                .map(Vec::as_slice)
                .unwrap_or(&[])
                .iter()
                .all(|dependency| done.contains(dependency));
            if ready {
                level.push(id.clone());
            } else {
                next.push(id.clone());
            }
        }
        if level.is_empty() {
            return Err(AppError::validation(
                "pre-comp dependency graph cannot be ordered",
            ));
        }
        for id in &level {
            done.insert(id.clone());
        }
        levels.push(level);
        remaining = next;
    }
    Ok(levels)
}

/// A stable queue of pending layer draws for one composition.
#[derive(Debug, Clone, Default)]
pub struct DrawQueue {
    items: VecDeque<String>,
}

impl DrawQueue {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn push(&mut self, layer_id: impl Into<String>) {
        self.items.push_back(layer_id.into());
    }
    pub fn pop(&mut self) -> Option<String> {
        self.items.pop_front()
    }
    pub fn len(&self) -> usize {
        self.items.len()
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use project_schema::{CompositionRole, Layer, Transform};

    fn composition(id: &str, role: CompositionRole, pre: &[&str]) -> Composition {
        let mut composition = Composition::pre_comp(id, id);
        composition.role = role;
        composition.pre_composition_ids = pre.iter().map(|value| (*value).to_owned()).collect();
        composition
    }

    fn layer(id: &str, visible: bool, start: u32, end: u32) -> Layer {
        Layer {
            id: id.to_owned(),
            name: id.to_owned(),
            visible,
            start_ms: start,
            end_ms: end,
            ..Layer::default()
        }
    }

    #[test]
    fn evaluation_order_places_pre_comps_first() -> Result<(), AppError> {
        let mut project = Project::default();
        project.compositions = vec![
            composition("main", CompositionRole::Main, &["b"]),
            composition("b", CompositionRole::PreComp, &["a"]),
            composition("a", CompositionRole::PreComp, &[]),
        ];
        project.main_composition_id = "main".to_owned();
        let graph = evaluate_comp_graph(&project)?;
        let position = |id: &str| {
            graph
                .evaluation_order
                .iter()
                .position(|value| value == id)
                .expect("composition in order")
        };
        assert!(position("a") < position("b"));
        assert!(position("b") < position("main"));
        Ok(())
    }

    #[test]
    fn dependency_cycles_are_rejected() {
        let mut project = Project::default();
        project.compositions = vec![
            composition("main", CompositionRole::Main, &["a"]),
            composition("a", CompositionRole::PreComp, &["main"]),
        ];
        project.main_composition_id = "main".to_owned();
        let error = evaluate_comp_graph(&project).expect_err("cycle must be rejected");
        assert_eq!(error.code, "validation");
        assert!(error.message.contains("cycle"));
    }

    #[test]
    fn unknown_pre_comp_reference_is_rejected() {
        let mut project = Project::default();
        project.compositions = vec![composition("main", CompositionRole::Main, &["missing"])];
        project.main_composition_id = "main".to_owned();
        assert!(evaluate_comp_graph(&project).is_err());
    }

    #[test]
    fn timeline_culling_is_inclusive_on_both_ends() {
        let layer = layer("l", true, 100, 200);
        assert!(!layer_is_active(&layer, 99));
        assert!(layer_is_active(&layer, 100));
        assert!(layer_is_active(&layer, 150));
        assert!(layer_is_active(&layer, 200));
        assert!(!layer_is_active(&layer, 201));

        let hidden = layer("l", false, 100, 200);
        assert!(!layer_is_active(&hidden, 150));
    }

    #[test]
    fn only_visible_in_range_layers_are_drawn() {
        let mut composition = Composition::pre_comp("c", "c");
        composition.layers = vec![
            layer("a", true, 0, 1000),
            layer("b", false, 0, 1000),
            layer("c", true, 0, 100),
            layer("d", true, 500, 1000),
        ];
        let active = active_layers(&composition, 50);
        let ids: Vec<&str> = active.iter().map(|entry| entry.layer.id.as_str()).collect();
        assert_eq!(ids, ["a", "c"]);

        let active = active_layers(&composition, 700);
        let ids: Vec<&str> = active.iter().map(|entry| entry.layer.id.as_str()).collect();
        assert_eq!(ids, ["a", "d"]);
    }

    #[test]
    fn dependency_levels_group_parallel_pre_comps() -> Result<(), AppError> {
        let mut project = Project::default();
        project.compositions = vec![
            composition("main", CompositionRole::Main, &["a", "b"]),
            composition("a", CompositionRole::PreComp, &[]),
            composition("b", CompositionRole::PreComp, &[]),
        ];
        project.main_composition_id = "main".to_owned();
        let levels = dependency_levels(&project)?;
        assert_eq!(levels.len(), 2);
        assert_eq!(levels[0].len(), 2);
        assert_eq!(levels[1], ["main"]);
        Ok(())
    }

    #[test]
    fn pre_comp_layers_are_resolved_from_layer_sources() -> Result<(), AppError> {
        let mut project = Project::default();
        let mut main = composition("main", CompositionRole::Main, &[]);
        let mut pre_comp_layer = layer("pre", true, 0, 1000);
        pre_comp_layer.kind = LayerKind::PreComp;
        pre_comp_layer.source_id = Some("sub".to_owned());
        main.layers.push(pre_comp_layer);
        project.compositions.push(main);
        project.main_composition_id = "main".to_owned();

        let needed = required_pre_comps_for_frame(&project, "main", 500)?;
        assert_eq!(needed, ["sub"]);

        let mut outside = project.clone();
        if let Some(composition) = outside
            .compositions
            .iter_mut()
            .find(|composition| composition.id == "main")
        {
            composition.layers[0].start_ms = 2000;
            composition.layers[0].end_ms = 3000;
        }
        assert!(required_pre_comps_for_frame(&outside, "main", 500)?.is_empty());
        Ok(())
    }

    #[test]
    fn transforms_default_without_error() {
        let uniform = TransformUniform::from_schema(&Transform::default(), 1.0);
        assert_eq!(uniform.scale, [1.0, 1.0]);
    }
}
