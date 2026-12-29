# flux-sched-rs

Rust bindings for [Fluxion](https://github.com/flux-framework/flux-sched), the
graph-based scheduler of the Flux Framework.

They wrap `reapi_cli`, the C interface that
[fluxion-go](https://github.com/flux-framework/fluxion-go) also uses. You load
a resource graph, match jobspecs against it, and cancel what you allocated. No
Flux instance has to be running.

## Usage

```rust
use flux_sched_rs::{Context, MatchOp};

// A resource graph in JGF and a Flux jobspec, both as text.
let options = r#"{"load_format": "jgf", "matcher_policy": "low"}"#;
let mut fluxion = Context::new(&graph, options)?;

if let Some(found) = fluxion.match_jobspec(MatchOp::Allocate, &jobspec)? {
    println!("job {} got {}", found.jobid, found.resources);
    fluxion.cancel(found.jobid)?;
}
```

`MatchOp` also covers reserving the next free time and matching without
allocating. `Context::satisfiable` asks whether a jobspec could ever fit, and
`Context::try_clone` copies a graph with its allocations so you can try
something and throw it away.

## Building

You need flux-sched installed. The build looks for `libreapi_cli.so` in:

1. the directory named by `FLUX_SCHED_LIB_DIR`,
2. `/opt/flux-sched/resource/reapi/bindings`, where a build of flux-sched in
   `/opt/flux-sched` leaves it,
3. the linker's own search path.

Your program has to find the library at run time too, through a run path or
`LD_LIBRARY_PATH`.

## Testing

```bash
cargo test
```

The tests call the real library; nothing is mocked. CI runs them in the
`fluxrm/flux-sched` containers, and again every week so that a change in
flux-sched shows up here.

## Releasing

1. Set the new `version` in `Cargo.toml`, commit, and wait for CI on `main`.
2. Tag it: `git tag v0.0.1 && git push origin v0.0.1`.
3. Log in once with `cargo login`. crates.io accounts are GitHub logins; the
   token comes from <https://crates.io/settings/tokens>.
4. `cargo publish --dry-run`, then `cargo publish`.

A published version cannot be deleted, only yanked.

## License

HPCIC DevTools is distributed under the terms of the MIT license.
All new contributions must be made under this license.

See [LICENSE](https://github.com/converged-computing/cloud-select/blob/main/LICENSE),
[COPYRIGHT](https://github.com/converged-computing/cloud-select/blob/main/COPYRIGHT), and
[NOTICE](https://github.com/converged-computing/cloud-select/blob/main/NOTICE) for details.

SPDX-License-Identifier: (MIT)

LLNL-CODE- 842614
