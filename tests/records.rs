mod records {
	use rust_apt::new_cache;
	use rust_apt::records::RecordField;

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

		let Some(record) = src_records.lookup("apt".to_string(), false) else {
			// No sources index available for the current system.
			return;
		};

		assert!(!record.package().is_empty());
		assert!(!record.version().is_empty());
		assert!(!record.section().is_empty());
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
