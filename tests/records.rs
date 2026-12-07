mod records {
	use std::fs;

	use rust_apt::config::Config;
	use rust_apt::new_cache;
	use rust_apt::records::{BuildDepType, RecordField, SourceRecord};

	struct TestConfig(std::path::PathBuf);

	impl Drop for TestConfig {
		fn drop(&mut self) {
			Config::new().reset();
			fs::remove_dir_all(&self.0).ok();
		}
	}

	fn test_directory() -> TestConfig {
		let directory = std::env::temp_dir().join(format!(
			"rust-apt-source-records-{}-{}",
			std::process::id(),
			std::time::SystemTime::now()
				.duration_since(std::time::UNIX_EPOCH)
				.unwrap()
				.as_nanos()
		));
		fs::create_dir(&directory).unwrap();
		TestConfig(directory)
	}

	#[test]
	fn fields() {
		let cache = new_cache!().unwrap();

		let cand = cache.get("apt").unwrap().candidate().unwrap();

		assert_eq!(
			cand.get_record(RecordField::Maintainer).unwrap(),
			"APT Development Team <deity@lists.debian.org>"
		);
		// Apt should not have a homepage
		assert!(cand.get_record(RecordField::Homepage).is_none());

		// This should also equal the same as the cand version
		assert_eq!(
			cand.get_record(RecordField::Version).unwrap(),
			cand.version()
		);

		// We can just print these for good luck.
		println!("Depends {:?}", cand.get_record(RecordField::Depends));
		println!("PreDepends {:?}", cand.get_record(RecordField::PreDepends));

		// This should be the same as what the Hash accessors will give.
		assert_eq!(cand.get_record("SHA256"), cand.sha256());

		let raw = cand.version_files().next().unwrap().lookup().as_str();
		let section = rust_apt::tagfile::TagSection::new(raw.trim_end_matches('\n')).unwrap();
		assert_eq!(section.get("Version").unwrap(), cand.version());
	}

	#[test]
	fn source() {
		let cache = new_cache!().unwrap();
		let Ok(src_records) = cache.source_records() else {
			// Most systems don't have `deb-src` enabled by default.
			return;
		};

		let Some(record) = src_records.lookup("apt".to_string(), false).unwrap() else {
			// No sources index available for the current system.
			return;
		};

		assert!(!record.package().is_empty());
		assert!(!record.version().is_empty());
		assert!(!record.section().is_empty());
	}

	#[test]
	fn build_dependencies_from_local_sources() {
		let directory = test_directory();
		let config = Config::new();
		let arch = config.find("APT::Architecture", "");
		let foreign_arch = if arch == "arm64" { "amd64" } else { "arm64" };
		config.set_vector("APT::Build-Profiles", &vec!["stage1"]);
		let dsc = directory.0.join("sample.dsc");
		fs::write(
			&dsc,
			format!(
				"Format: 3.0 (native)\nSource: sample\nVersion: 1\nBuild-Depends: missing (>= 2) \
				 | available, qualified:native, host [{arch}], foreign [{foreign_arch}], hidden \
				 <!stage1>\nBuild-Depends-Indep: indep\nBuild-Depends-Arch: \
				 arch\nBuild-Conflicts: conflict (<< 3)\nBuild-Conflicts-Indep: \
				 conflict-indep\nBuild-Conflicts-Arch: conflict-arch\n\n"
			),
		)
		.unwrap();
		let record = SourceRecord::from_file(dsc.to_str().unwrap(), false).unwrap();
		assert_eq!(record.package, "sample");
		assert_eq!(record.version, "1");
		let deps = &record.dependencies;
		assert_eq!(deps[0].package, "missing");
		assert_eq!(deps[0].comparison, ">=");
		assert_eq!(deps[0].version, "2");
		assert!(deps[0].or_next);
		assert_eq!(deps[1].package, "available");
		assert!(!deps[1].or_next);
		assert!(deps.iter().any(|dep| dep.package == "qualified:native"));
		assert!(deps.iter().any(|dep| dep.package == "host"));
		assert!(
			!deps
				.iter()
				.any(|dep| matches!(dep.package.as_str(), "foreign" | "hidden"))
		);
		let kinds: Vec<_> = deps.iter().map(|dep| dep.kind).collect();
		for kind in [
			BuildDepType::BuildDepend,
			BuildDepType::BuildDependIndep,
			BuildDepType::BuildDependArch,
			BuildDepType::BuildConflict,
			BuildDepType::BuildConflictIndep,
			BuildDepType::BuildConflictArch,
		] {
			assert!(kinds.contains(&kind));
		}
		let arch_only = SourceRecord::from_file(dsc.to_str().unwrap(), true).unwrap();
		assert!(!arch_only.dependencies.iter().any(|dep| matches!(
			dep.kind,
			BuildDepType::BuildDependIndep | BuildDepType::BuildConflictIndep
		)));
		config.set("APT::Architecture", foreign_arch);
		let cross = SourceRecord::from_file(dsc.to_str().unwrap(), false).unwrap();
		assert!(
			cross
				.dependencies
				.iter()
				.any(|dep| dep.package == "foreign")
		);
		assert!(!cross.dependencies.iter().any(|dep| dep.package == "host"));
		config.set("APT::Architecture", &arch);

		fs::create_dir(directory.0.join("debian")).unwrap();
		let control = directory.0.join("debian/control");
		fs::write(
			&control,
			"Source: local-tree\nBuild-Depends: available\n\nPackage: local-tree\nArchitecture: \
			 any\nDescription: fixture\n",
		)
		.unwrap();
		let local = SourceRecord::from_file(directory.0.to_str().unwrap(), false).unwrap();
		assert_eq!(local.package, "local-tree");
		assert_eq!(local.version, "");
		assert_eq!(local.dependencies[0].package, "available");
		fs::write(
			&dsc,
			"Source: broken\nVersion: 1\nBuild-Depends: invalid (>=\n\n",
		)
		.unwrap();
		assert!(SourceRecord::from_file(dsc.to_str().unwrap(), false).is_err());
		assert!(
			SourceRecord::from_file(directory.0.join("missing.dsc").to_str().unwrap(), false)
				.is_err()
		);
		assert!(SourceRecord::from_file(directory.0.to_str().unwrap(), false).is_ok());
		drop(directory);
		assert_eq!(record.dependencies[0].package, "missing");
	}

	#[test]
	fn checked_source_lookup_and_release_matching() {
		let directory = test_directory();
		let arch = Config::new().find("APT::Architecture", "");
		let repo = directory.0.join("repo");
		let lists = directory.0.join("lists");
		fs::create_dir_all(lists.join("partial")).unwrap();
		let mut sources = String::new();
		for (suite, version) in [("stable", "1"), ("edge", "2")] {
			let release = repo.join(suite);
			fs::create_dir_all(&release).unwrap();
			fs::write(
				release.join("Release"),
				format!(
					"Origin: RustAptFixture\nLabel: RustAptFixture\nSuite: {suite}\nCodename: \
					 {suite}-code\nVersion: {version}\n"
				),
			)
			.unwrap();
			fs::write(
				release.join("Sources"),
				format!(
					"Package: sample\nBinary: sample-bin\nVersion: {version}\nMaintainer: Test \
					 <test@example.invalid>\nSection: devel\nBuild-Depends: dep-{suite}\n\n"
				),
			)
			.unwrap();
			fs::write(
				release.join("Packages"),
				format!(
					"Package: sample-bin\nSource: sample\nVersion: {version}\nArchitecture: \
					 {arch}\nDescription: fixture\n\n"
				),
			)
			.unwrap();
			sources.push_str(&format!(
				"deb [trusted=yes] file:{} ./\ndeb-src [trusted=yes] file:{} ./\n",
				release.display(),
				release.display()
			));
		}
		let sources_list = directory.0.join("sources.list");
		fs::write(&sources_list, sources).unwrap();
		let config = Config::new_clear();
		config.set("Dir::Etc::sourcelist", sources_list.to_str().unwrap());
		config.set("Dir::Etc::sourceparts", "-");
		config.set("Dir::State::lists", lists.to_str().unwrap());
		config.set("Dir::Cache::pkgcache", "");
		config.set("Dir::Cache::srcpkgcache", "");
		config.set("Acquire::Languages", "none");
		config.set("Acquire::GzipIndexes", "false");
		new_cache!()
			.unwrap()
			.update(&mut rust_apt::progress::AcquireProgress::quiet())
			.unwrap();
		let cache = new_cache!().unwrap();
		let records = cache.source_records().unwrap();
		assert!(
			records
				.lookup("sample-bin".into(), false)
				.unwrap()
				.is_some()
		);
		records.restart();
		assert!(records.lookup("sample-bin".into(), true).unwrap().is_none());
		let mut owned = Vec::new();
		while let Some(record) = records.lookup("sample".into(), true).unwrap() {
			let suite = if record.version() == "1" { "stable" } else { "edge" };
			assert!(record.matches_release(&cache, suite));
			assert!(record.matches_release(&cache, &format!("n={suite}-code")));
			assert!(record.matches_release(&cache, "o=RustAptFixture"));
			assert!(!record.matches_release(&cache, "does-not-exist"));
			let other_suite = if suite == "stable" { "edge" } else { "stable" };
			assert!(!record.matches_release(&cache, other_suite));
			owned.push(record.build_dependencies(false).unwrap());
		}
		assert_eq!(owned.len(), 2);
		assert!(records.lookup("sample".into(), true).unwrap().is_some());
		drop(cache);
		assert_eq!(owned[0][0].package, "dep-stable");
		assert_eq!(owned[1][0].package, "dep-edge");

		for path in fs::read_dir(lists).unwrap() {
			let path = path.unwrap().path();
			if path
				.file_name()
				.unwrap()
				.to_string_lossy()
				.ends_with("_Sources")
			{
				fs::write(path, "not a control field\n\n").unwrap();
			}
		}
		let cache = new_cache!().unwrap();
		let records = cache.source_records().unwrap();
		assert!(records.lookup("sample".into(), true).is_err());
	}
}

#[cfg(feature = "serde")]
mod serialization {
	use rust_apt::Cache;
	use serde::ser::{Impossible, SerializeStruct};
	use serde::{Serialize, Serializer};
	use serde_json::{Map, Value, json};

	// JSON accepts incorrect struct lengths, so capture the declared count too.
	struct Audit;
	struct Fields {
		name: &'static str,
		declared: usize,
		values: Map<String, Value>,
	}

	impl SerializeStruct for Fields {
		type Error = serde_json::Error;
		type Ok = Value;

		fn serialize_field<T: ?Sized + Serialize>(
			&mut self,
			key: &'static str,
			value: &T,
		) -> Result<(), Self::Error> {
			self.values.insert(key.into(), serde_json::to_value(value)?);
			Ok(())
		}

		fn end(self) -> Result<Value, Self::Error> {
			Ok(json!({"name": self.name, "declared": self.declared,
                "value": self.values }))
		}
	}

	macro_rules! unsupported {
        ($(fn $name:ident($($arg:ident: $ty:ty),*) -> $out:ty;)+) => {$(
            fn $name(self, $($arg: $ty),*) -> Result<$out, Self::Error> {
                Err(serde::ser::Error::custom("audit accepts struct roots only"))
            }
        )+};
    }

	impl Serializer for Audit {
		type Error = serde_json::Error;
		type Ok = Value;
		type SerializeMap = Impossible<Value, Self::Error>;
		type SerializeSeq = Impossible<Value, Self::Error>;
		type SerializeStruct = Fields;
		type SerializeStructVariant = Impossible<Value, Self::Error>;
		type SerializeTuple = Impossible<Value, Self::Error>;
		type SerializeTupleStruct = Impossible<Value, Self::Error>;
		type SerializeTupleVariant = Impossible<Value, Self::Error>;

		unsupported! {
			fn serialize_bool(_v: bool) -> Value;
			fn serialize_i8(_v: i8) -> Value;
			fn serialize_i16(_v: i16) -> Value;
			fn serialize_i32(_v: i32) -> Value;
			fn serialize_i64(_v: i64) -> Value;
			fn serialize_u8(_v: u8) -> Value;
			fn serialize_u16(_v: u16) -> Value;
			fn serialize_u32(_v: u32) -> Value;
			fn serialize_u64(_v: u64) -> Value;
			fn serialize_f32(_v: f32) -> Value;
			fn serialize_f64(_v: f64) -> Value;
			fn serialize_char(_v: char) -> Value;
			fn serialize_str(_v: &str) -> Value;
			fn serialize_bytes(_v: &[u8]) -> Value;
			fn serialize_none() -> Value;
			fn serialize_unit() -> Value;
			fn serialize_unit_struct(_name: &'static str) -> Value;
			fn serialize_unit_variant(_name: &'static str, _index: u32, _variant: &'static str) -> Value;
			fn serialize_seq(_len: Option<usize>) -> Self::SerializeSeq;
			fn serialize_tuple(_len: usize) -> Self::SerializeTuple;
			fn serialize_tuple_struct(_name: &'static str, _len: usize) -> Self::SerializeTupleStruct;
			fn serialize_tuple_variant(_name: &'static str, _index: u32, _variant: &'static str, _len: usize) -> Self::SerializeTupleVariant;
			fn serialize_map(_len: Option<usize>) -> Self::SerializeMap;
			fn serialize_struct_variant(_name: &'static str, _index: u32, _variant: &'static str, _len: usize) -> Self::SerializeStructVariant;
		}

		fn serialize_struct(self, name: &'static str, len: usize) -> Result<Fields, Self::Error> {
			Ok(Fields {
				name,
				declared: len,
				values: Map::new(),
			})
		}

		fn serialize_some<T: ?Sized + Serialize>(self, _v: &T) -> Result<Value, Self::Error> {
			Err(serde::ser::Error::custom("not a struct"))
		}

		fn serialize_newtype_struct<T: ?Sized + Serialize>(
			self,
			_name: &'static str,
			_v: &T,
		) -> Result<Value, Self::Error> {
			Err(serde::ser::Error::custom("not a struct"))
		}

		fn serialize_newtype_variant<T: ?Sized + Serialize>(
			self,
			_name: &'static str,
			_index: u32,
			_variant: &'static str,
			_v: &T,
		) -> Result<Value, Self::Error> {
			Err(serde::ser::Error::custom("not a struct"))
		}
	}

	struct Fixture(std::path::PathBuf);

	impl Drop for Fixture {
		fn drop(&mut self) { std::fs::remove_dir_all(&self.0).unwrap(); }
	}

	fn fixture_cache() -> (Fixture, Cache) {
		let arch = rust_apt::config::Config::new().find("APT::Architecture", "");
		let fixture = Fixture(std::env::temp_dir().join(format!(
			"rust-apt-serde-{}-{}", std::process::id(),
			std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
		)));
		std::fs::create_dir(&fixture.0).unwrap();
		let mut paths = Vec::new();
		for source in ["first", "second"] {
			let path = fixture.0.join(format!("{source}_Packages"));
			let mut records = String::new();
			for version in ["1", "2"] {
				records.push_str(&format!(
					"Package: serde-fixture\nVersion: {version}\nArchitecture: \
					 {arch}\nInstalled-Size: 42\nSize: 99\nDepends: first (>= 1) | second, \
					 third\nProvides: virtual-fixture\nDescription: fixture {source}\n \
					 continuation for {source}\n .\n final paragraph\nX-Record-Source: {source}\n"
				));
				if version == "2" {
					records.push_str(if source == "first" {
						"Homepage: https://example.invalid/fixture\n"
					} else {
						"SHA256: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n"
					});
				}
				records.push('\n');
			}
			std::fs::write(&path, records).unwrap();
			paths.push(path.to_str().unwrap().to_string());
		}
		let cache = Cache::new(&paths).unwrap();
		(fixture, cache)
	}

	#[test]
	fn existing_json_output_is_preserved() {
		let (_fixture, cache) = fixture_cache();
		let arch = rust_apt::config::Config::new().find("APT::Architecture", "");
		let package = cache.get("serde-fixture").unwrap();
		assert_eq!(package.versions().count(), 2);
		for version in package.versions() {
			let mut actual = serde_json::to_value(&version).unwrap();
			let files = actual
				.as_object_mut()
				.unwrap()
				.remove("package_files")
				.unwrap();
			assert_eq!(files.as_array().unwrap().len(), 2);
			for file in files.as_array().unwrap() {
				let keys = file
					.as_object()
					.unwrap()
					.keys()
					.map(String::as_str)
					.collect::<std::collections::BTreeSet<_>>();
				let expected = [
					"priority",
					"filename",
					"archive",
					"origin",
					"codename",
					"label",
					"component",
					"arch",
					"site",
					"index_type",
				]
				.into_iter()
				.collect();
				assert_eq!(keys, expected);
				assert!(file["priority"].is_i64());
				for (key, value) in file.as_object().unwrap() {
					if key != "priority" {
						assert!(value.is_null() || value.is_string());
					}
				}
			}
			let mut expected = json!({
				"Package": "serde-fixture", "Version": version.version(),
				"Architecture": arch, "Installed-Size": "42", "Size": "99",
				"Depends": [
					[{"name": "first", "comp": ">=", "version": "1"},
					 {"name": "second", "comp": null, "version": null}],
					[{"name": "third", "comp": null, "version": null}]
				]
			});
			if version.version() == "2" {
				expected["Homepage"] = "https://example.invalid/fixture".into();
				expected["SHA256"] =
					"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into();
			}
			assert_eq!(actual, expected);
		}
	}

	#[test]
	fn exact_record_serialization() {
		let (_fixture, cache) = fixture_cache();
		let package = cache.get("serde-fixture").unwrap();
		for version in package.versions() {
			let files: Vec<_> = version.version_files().collect();
			assert_eq!(files.len(), 2);
			for file in &files {
				let source = if file
					.package_file()
					.filename()
					.unwrap()
					.ends_with("first_Packages")
				{
					"first"
				} else {
					"second"
				};
				let raw = file.lookup().as_str();
				let data = serde_json::to_value(file).unwrap();
				assert!(data.as_object().unwrap().values().all(Value::is_string));
				assert_eq!(data["Version"], version.version());
				assert_eq!(data["Installed-Size"], "42");
				assert_eq!(data["Size"], "99");
				assert_eq!(data["Depends"], "first (>= 1) | second, third");
				assert_eq!(data["Provides"], "virtual-fixture");
				assert_eq!(data["X-Record-Source"], source);
				assert_eq!(
					data["Description"],
					format!("fixture {source}\n continuation for {source}\n .\n final paragraph")
				);
				assert_eq!(
					data.get("Homepage").is_some(),
					version.version() == "2" && source == "first"
				);
				assert_eq!(
					data.get("SHA256").is_some(),
					version.version() == "2" && source == "second"
				);
				assert!(data.get("package_files").is_none());

				// Moving the shared parser must not change an already copied
				// record.
				for other in &files {
					let _ = other.lookup();
				}
				assert!(raw.contains(&format!("X-Record-Source: {source}\n")));
			}
		}
	}

	#[test]
	fn struct_field_counts_match_emitted_fields() {
		let (_fixture, cache) = fixture_cache();
		let package = cache.get("serde-fixture").unwrap();
		let mut counts = Vec::new();
		for version in package.versions() {
			let audit = version.serialize(Audit).unwrap();
			counts.push((
				audit["name"].clone(),
				audit["declared"].as_u64().unwrap() as usize,
				audit["value"].as_object().unwrap().len(),
			));
			for file in version.package_files() {
				let audit = file.serialize(Audit).unwrap();
				counts.push((
					audit["name"].clone(),
					audit["declared"].as_u64().unwrap() as usize,
					audit["value"].as_object().unwrap().len(),
				));
			}
		}
		assert!(
			counts
				.iter()
				.all(|(_, declared, actual)| declared == actual),
			"{counts:?}"
		);
	}
}
