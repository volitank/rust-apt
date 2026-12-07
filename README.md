# RUST-APT

`rust-apt` provides bindings to `libapt-pkg`.

Currently `rust-apt` has most functionality available such as basic querying of package information,
Installing and removing packages, updating the package lists and upgrading the system.

If you find something missing, please make an Issue to request the feature.

### *This API is subject to change at any time*

`rust-apt` is stable for use, but breaking changes are possible.
Breaking changes will be on the minor, never on the patch.

`src/raw` contains the direct C++ bindings to `libapt-pkg` that are defined in `apt-pkg-c`

These are generally considered safe, but may cause segfaults if you do something wrong.
We offer no safety guarantees for using the `raw` bindings directly.

If you find a way to segfault without using the `raw` bindings directly, please report this as a bug.

# Documentation and Examples

For more instructions on how to use `rust-apt` see our [docs.rs](https://docs.rs/rust-apt/latest/rust_apt) page.

## Source build dependencies

`SourceRecords::lookup` returns `Err(AptErrors)` on lookup failure and `Ok(None)`
at the end of the search, which resets the cursor. Drop its parser borrow
before looking up the next record. The parser's `build_dependencies(arch_only)`
returns owned dependencies with comparisons, alternatives and their source field
types. libapt filters restrictions using `APT::Architecture` and
`APT::Build-Profiles`; callers select the architecture to parse for when
cross-building. `:native` and other multiarch qualifiers are retained.
`arch_only` excludes the Build-Depends-Indep and Build-Conflicts-Indep fields.

`SourceRecord::from_file` reads a local `.dsc` or a source tree containing
`debian/control`. The returned name, version and dependencies outlive the parser;
the version can be empty for a source tree. Missing files and malformed
dependencies return errors.

A parser's `matches_release(cache, selector)` uses APT's release matching with the
same cache used to create the source records. Records without associated release
metadata are accepted, matching APT's source selection behavior. These APIs
provide metadata; callers own source/version selection and transaction resolution.

## Optional Serde feature

Enable `serde` to serialize package metadata. `Version` preserves its existing
aggregate view: each selected control field takes its first available value
across the version's records. It also contains `package_files` and structured
dependency groups. Missing optional fields are omitted; Description and Provides
are not part of this view.

`VersionFile` instead serializes the fields of one binary-package control record
as a map of strings, including fields such as Description, Provides and custom
fields. It does not add index metadata or parsed dependency groups. For example:

```json
{
  "Package": "example",
  "Version": "1.0",
  "Installed-Size": "42",
  "Size": "99",
  "Depends": "first | second, third"
}
```

Sizes retain Debian's units: `Installed-Size` is KiB and `Size` is bytes.
Dependency expressions remain strings. Multiline values retain continuation
lines, including their indentation and description paragraph markers (` .`).
Missing fields are omitted, and no values come from another record. Field order
and original control-file formatting are not preserved. Parse errors are returned
through the serializer. Existing `Version` and `PackageFile` output is unchanged.

For the original text instead of a field map, `version_file.lookup().as_str()`
returns an owned copy of the selected record, also without the `serde` feature.

# License Note

This crate is licensed under the GPLv3 or later.

# Building

`libapt-pkg-dev` must be installed. Minimum supported version is `2.0.2`.

# Thread safety

It is not advised to use this crate in multiple threads.

You're free to try it but development will not be focused on making this crate thread safe.

# Development

Make sure `cargo` and `rustup` are installed before you run the following commands.

You will need the stable and nightly toolchain. Nightly is only used for `rustfmt`.

Install `just`, a command runner we use to simplify some tasks.

```console
cargo install just
```

Now that `cargo` and `just` are installed, You can setup your dev environment.

`setup-dev` will:

* Install the necessary dependencies with `apt`.

* Ensure the proper toolchains are installed with `rustup`.

* Create `compile_commands.json` with `bear` for better c++ linting

```console
just setup-dev
```

Before you commit, check formatting and basic code QA.

```console
just fmt
just check
```
