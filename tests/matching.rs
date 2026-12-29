//! Matches jobspecs against small graphs with the Fluxion library itself.

use flux_sched_rs::{Context, MatchOp};
use serde_json::{json, Value};

/// A cluster of `nodes` nodes with `cores` cores each, in JGF.
fn graph(nodes: u64, cores: u64) -> String {
    let mut vertices = Vec::new();
    let mut edges = Vec::new();
    let mut next_id = 0u64;
    let mut vertex = |kind: &str, index: u64, rank: i64, path: &str| {
        let id = next_id;
        next_id += 1;
        vertices.push(json!({
            "id": id.to_string(),
            "metadata": {
                "type": kind,
                "basename": kind,
                "name": format!("{kind}{index}"),
                "id": index,
                "uniq_id": id,
                "rank": rank,
                "exclusive": false,
                "unit": "",
                "size": 1,
                "paths": { "containment": path },
            },
        }));
        id
    };

    let cluster = vertex("cluster", 0, -1, "/cluster0");
    for n in 0..nodes {
        let node_path = format!("/cluster0/node{n}");
        let node = vertex("node", n, n as i64, &node_path);
        edges.push((cluster, node));
        for c in 0..cores {
            let core = vertex("core", c, n as i64, &format!("{node_path}/core{c}"));
            edges.push((node, core));
        }
    }

    let edges: Vec<Value> = edges
        .into_iter()
        .map(|(source, target)| {
            json!({
                "source": source.to_string(),
                "target": target.to_string(),
                "metadata": { "subsystem": "containment" },
            })
        })
        .collect();
    json!({ "graph": { "nodes": vertices, "edges": edges } }).to_string()
}

/// A jobspec for `cores` cores on one node.
fn jobspec(cores: u64) -> String {
    json!({
        "version": 9999,
        "resources": [{
            "type": "node",
            "count": 1,
            "with": [{
                "type": "slot",
                "count": 1,
                "label": "default",
                "with": [{ "type": "core", "count": cores }],
            }],
        }],
        "attributes": { "system": { "duration": 3600 } },
        "tasks": [{
            "command": ["app"],
            "slot": "default",
            "count": { "per_slot": 1 },
        }],
    })
    .to_string()
}

/// The nodes in matched resources written as JGF, by their paths.
fn nodes_of(resources: &str) -> Vec<String> {
    let resources: Value = serde_json::from_str(resources).unwrap();
    let mut paths: Vec<String> = resources["graph"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|vertex| vertex["metadata"]["type"] == "node")
        .map(|vertex| {
            vertex["metadata"]["paths"]["containment"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    paths.sort();
    paths
}

fn options(policy: &str) -> String {
    json!({
        "matcher_policy": policy,
        "load_format": "jgf",
        "match_format": "jgf",
    })
    .to_string()
}

fn allocate(fluxion: &mut Context, cores: u64) -> Option<flux_sched_rs::Match> {
    fluxion
        .match_jobspec(MatchOp::Allocate, &jobspec(cores))
        .unwrap()
}

#[test]
fn allocates_until_the_graph_is_full_and_again_after_a_cancel() {
    let mut fluxion = Context::new(&graph(2, 4), &options("low")).unwrap();

    let first = allocate(&mut fluxion, 4).expect("the first node is free");
    let second = allocate(&mut fluxion, 4).expect("the second node is free");
    assert_ne!(first.jobid, second.jobid);
    assert_ne!(nodes_of(&first.resources), nodes_of(&second.resources));
    assert!(!first.reserved);
    assert_eq!(first.at, 0);

    assert!(allocate(&mut fluxion, 4).is_none(), "both nodes are full");
    assert!(allocate(&mut fluxion, 1).is_none(), "no core is free");

    fluxion.cancel(first.jobid).unwrap();
    let third = allocate(&mut fluxion, 4).expect("the first node is free again");
    assert_eq!(nodes_of(&third.resources), nodes_of(&first.resources));
}

#[test]
fn the_policy_decides_which_node_is_taken() {
    // "low" takes the resource with the lowest id first and "high" the
    // highest, so on an empty graph they start at opposite ends.
    let mut low = Context::new(&graph(4, 4), &options("low")).unwrap();
    let mut high = Context::new(&graph(4, 4), &options("high")).unwrap();

    let found = allocate(&mut low, 2).unwrap();
    assert_eq!(nodes_of(&found.resources), ["/cluster0/node0"]);
    let found = allocate(&mut high, 2).unwrap();
    assert_eq!(nodes_of(&found.resources), ["/cluster0/node3"]);
}

#[test]
fn satisfiable_is_about_the_whole_graph_and_not_what_is_free() {
    let mut fluxion = Context::new(&graph(1, 4), &options("low")).unwrap();
    allocate(&mut fluxion, 4).expect("the node is free");

    // Nothing is free, and four cores on a node is still satisfiable.
    assert!(allocate(&mut fluxion, 4).is_none());
    assert!(fluxion.satisfiable(&jobspec(4)).unwrap());
    // No node has five cores.
    assert!(!fluxion.satisfiable(&jobspec(5)).unwrap());

    // The same two cases as one call.
    let op = MatchOp::AllocateWithSatisfiability;
    assert_eq!(fluxion.match_jobspec(op, &jobspec(4)).unwrap(), None);
    let error = fluxion.match_jobspec(op, &jobspec(5)).unwrap_err();
    assert_eq!(error.errno, 19, "ENODEV: {error}");
}

#[test]
fn a_match_without_allocating_leaves_the_resources_free() {
    let mut fluxion = Context::new(&graph(1, 4), &options("low")).unwrap();

    for _ in 0..3 {
        let found = fluxion
            .match_jobspec(MatchOp::WithoutAllocating, &jobspec(4))
            .unwrap()
            .expect("the node is still free");
        assert_eq!(nodes_of(&found.resources), ["/cluster0/node0"]);
    }
    allocate(&mut fluxion, 4).expect("the node is still free");
}

#[test]
fn a_clone_is_independent_of_the_context_it_was_made_from() {
    let mut original = Context::new(&graph(1, 4), &options("low")).unwrap();
    let held = allocate(&mut original, 2).expect("two cores are free");

    // The clone starts with what was allocated and goes its own way.
    let mut copy = original.try_clone().unwrap();
    allocate(&mut copy, 2).expect("two cores are left in the clone");
    assert!(allocate(&mut copy, 1).is_none(), "the clone is full");

    allocate(&mut original, 2).expect("two cores are left in the original");
    copy.cancel(held.jobid).unwrap();
    assert!(allocate(&mut original, 1).is_none(), "the original is full");
}

#[test]
fn errors_say_what_fluxion_said() {
    let mut fluxion = Context::new(&graph(1, 4), &options("low")).unwrap();

    let error = fluxion
        .match_jobspec(MatchOp::Allocate, "not a jobspec")
        .unwrap_err();
    assert_eq!(error.call, "reapi_cli_match");
    assert!(error.message.contains("obspec"), "{error}");

    let error = fluxion.satisfiable("not a jobspec").unwrap_err();
    assert_eq!(error.call, "reapi_cli_match_satisfy");

    let error = fluxion.cancel(99).unwrap_err();
    assert!(error.message.contains("nonexistent job 99"), "{error}");
    assert!(!error.message.contains("obspec"), "an old message: {error}");

    let error = Context::new("{}", "{}").unwrap_err();
    assert_eq!(error.call, "reapi_cli_initialize");
    assert!(!error.message.contains("nonexistent job"), "{error}");
    assert!(error
        .to_string()
        .contains("reapi_cli_initialize returned -1"));

    let error = Context::new("a\0b", "{}").unwrap_err();
    assert!(error.message.contains("NUL"), "{error}");
}

#[test]
fn many_contexts_can_be_made_one_after_another_and_on_other_threads() {
    // A scheduler that keeps no state loads the graph for every decision.
    for round in 0..200 {
        let mut fluxion = Context::new(&graph(4, 8), &options("low")).unwrap();
        let found = allocate(&mut fluxion, 8);
        assert!(found.is_some(), "round {round}");
    }

    let handles: Vec<_> = (0..4)
        .map(|_| {
            let mut fluxion = Context::new(&graph(2, 4), &options("high")).unwrap();
            std::thread::spawn(move || {
                let found = allocate(&mut fluxion, 4).unwrap();
                nodes_of(&found.resources)
            })
        })
        .collect();
    for handle in handles {
        assert_eq!(handle.join().unwrap(), ["/cluster0/node1"]);
    }
}

#[test]
fn a_full_graph_reserves_the_next_free_time() {
    let mut fluxion = Context::new(&graph(1, 4), &options("low")).unwrap();
    allocate(&mut fluxion, 4).expect("the node is free");

    // The jobspec asks for an hour, so the node is next free at 3600 and
    // then at 7200.
    let op = MatchOp::AllocateOrElseReserve;
    let first = fluxion.match_jobspec(op, &jobspec(4)).unwrap().unwrap();
    assert!(first.reserved);
    assert_eq!(first.at, 3600);
    let second = fluxion.match_jobspec(op, &jobspec(4)).unwrap().unwrap();
    assert!(second.reserved);
    assert_eq!(second.at, 7200);

    // A cancelled reservation gives its time back.
    fluxion.cancel(second.jobid).unwrap();
    let again = fluxion.match_jobspec(op, &jobspec(4)).unwrap().unwrap();
    assert_eq!(again.at, 7200);
}

#[test]
fn a_future_match_says_when_and_holds_nothing() {
    let mut fluxion = Context::new(&graph(1, 4), &options("low")).unwrap();
    allocate(&mut fluxion, 4).expect("the node is free");

    let op = MatchOp::WithoutAllocatingFuture;
    for _ in 0..2 {
        let found = fluxion.match_jobspec(op, &jobspec(4)).unwrap().unwrap();
        assert_eq!(found.at, 3600, "nothing was reserved by the last look");
        assert!(!found.reserved);
        assert_eq!(found.jobid, u64::MAX, "a look has no job to cancel");
        assert!(found.overhead >= 0.0);
        assert_eq!(nodes_of(&found.resources), ["/cluster0/node0"]);
    }
}

#[test]
fn a_graph_in_jgf_must_be_named_as_such() {
    // Fluxion reads GRUG unless told otherwise.
    let error = Context::new(&graph(1, 4), "").unwrap_err();
    assert!(error.message.contains("grug"), "{error}");

    let mut fluxion = Context::new(&graph(1, 4), r#"{"load_format": "jgf"}"#).unwrap();
    assert!(allocate(&mut fluxion, 4).is_some());
    assert_eq!(format!("{fluxion:?}"), "Context { .. }");
}
