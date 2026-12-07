mod common;

mod cache {
	use std::collections::HashMap;
	use std::fmt::Write as _;

	use cxx::{CxxVector, UniquePtr};
	use rust_apt::cache::*;
	use rust_apt::config::Config;
	use rust_apt::progress::AcquireProgress;
	use rust_apt::raw::{IntoRawIter, ItemDesc, create_acquire};
	use rust_apt::util::*;
	use rust_apt::{DepType, new_cache};

	use super::common;

	struct AptTestConfig(std::path::PathBuf);

	impl Drop for AptTestConfig {
		fn drop(&mut self) {
			Config::new().reset();
			std::fs::remove_dir_all(&self.0).ok();
		}
	}

	fn use_package_fixture_repository() -> AptTestConfig {
		let temp_dir = std::env::temp_dir().join(format!(
			"rust-apt-package-fixtures-{}-{}",
			std::process::id(),
			std::time::SystemTime::now()
				.duration_since(std::time::UNIX_EPOCH)
				.unwrap()
				.as_nanos()
		));
		let lists_dir = temp_dir.join("lists");
		std::fs::create_dir_all(lists_dir.join("partial")).unwrap();

		let repository = common::cache_dir().canonicalize().unwrap();
		let sources = temp_dir.join("sources.list");
		std::fs::write(
			&sources,
			format!("deb [trusted=yes] file:{} ./\n", repository.display()),
		)
		.unwrap();

		let config = Config::new_clear();
		config.set("Dir::Etc::sourcelist", sources.to_str().unwrap());
		config.set("Dir::Etc::sourceparts", "-");
		config.set("Dir::State::lists", lists_dir.to_str().unwrap());
		config.set("Dir::Cache::pkgcache", "");
		config.set("Dir::Cache::srcpkgcache", "");
		config.set("Acquire::Languages", "none");

		let cache = new_cache!().unwrap();
		cache.update(&mut AcquireProgress::quiet()).unwrap();

		AptTestConfig(temp_dir)
	}

	// This is a manual test. I don't know a good way to dynamically test this
	// Maybe by installing a test-deb with certain depends and checking the
	// packages?
	#[test]
	fn auto_removeable() {
		let cache = new_cache!().unwrap();

		let sort = PackageSort::default().auto_removable().names();

		for pkg in cache.packages(&sort) {
			println!("{}", pkg.name())
		}
	}

	#[test]
	fn manually_installed() {
		let cache = new_cache!().unwrap();

		let sort = PackageSort::default().manually_installed().names();

		for pkg in cache.packages(&sort) {
			println!("{}", pkg.name())
		}
	}

	#[test]
	fn time_cache_iter() {
		let cache = new_cache!().unwrap();

		let sort = PackageSort::default().include_virtual();

		use std::time::Instant;

		let now = Instant::now();
		dbg!(cache.packages(&sort).count());
		let elapsed = now.elapsed();
		println!("Elapsed: {:.2?}", elapsed);

		let now = Instant::now();
		dbg!(cache.iter().count());
		let elapsed = now.elapsed();
		println!("Elapsed: {:.2?}", elapsed);

		let now = Instant::now();
		dbg!(unsafe { cache.begin().raw_iter().count() });
		let elapsed = now.elapsed();
		println!("Elapsed: {:.2?}", elapsed);
	}

	#[test]
	fn with_debs() {
		let cache = new_cache!(&[
			common::cache_file("apt.deb"),
			common::cache_file("dep-pkg1_0.0.1.deb"),
		])
		.unwrap();

		cache.get("apt").unwrap().get_version("5000:1.0.0").unwrap();
		cache.get("dep-pkg1").unwrap();

		assert!(new_cache!(&[common::cache_file("this-file-doesnt-exist.deb")]).is_err());

		// Check if it errors on a garbage empty file as well
		// signal: 11, SIGSEGV: invalid memory reference
		assert!(new_cache!(&[common::cache_file("pkg.deb")]).is_err());
	}

	#[test]
	fn with_packages() {
		let cache = new_cache!(&[common::cache_file("Packages")]).unwrap();

		cache.get("apt").unwrap().get_version("5000:1.0.0").unwrap();
		cache.get("broken-or-dep").unwrap();
		cache.get("dep-pkg1").unwrap().get_version("0.0.1").unwrap();
		cache.get("dep-pkg1").unwrap().get_version("0.0.2").unwrap();
		cache.get("dep-pkg2").unwrap();
		cache.get("no-description").unwrap();

		assert!(new_cache!(&[common::cache_file("Packages.gz")]).is_err());
	}

	#[test]
	fn update_falls_back_to_release_and_detached_signature() {
		let temp_dir = std::env::temp_dir().join(format!(
			"rust-apt-release-fallback-{}-{}",
			std::process::id(),
			std::time::SystemTime::now()
				.duration_since(std::time::UNIX_EPOCH)
				.unwrap()
				.as_nanos()
		));
		let _cleanup = AptTestConfig(temp_dir.clone());
		let fixture_dir = std::path::Path::new("tests/files/release-fallback");
		let repo = fixture_dir.join("repo").canonicalize().unwrap();
		let lists_dir = temp_dir.join("lists");
		let config = Config::new_clear();
		assert!(!repo.join("dists/test/InRelease").exists());

		std::fs::create_dir_all(lists_dir.join("partial")).unwrap();

		let sources = temp_dir.join("sources.list");
		std::fs::write(
			&sources,
			format!(
				"deb [arch=amd64 signed-by={}] file:{} test main\n",
				fixture_dir
					.join("test-key.asc")
					.canonicalize()
					.unwrap()
					.display(),
				repo.display()
			),
		)
		.unwrap();

		config.set("Dir::Etc::sourcelist", sources.to_str().unwrap());
		config.set("Dir::Etc::sourceparts", "-");
		config.set("Dir::State::lists", lists_dir.to_str().unwrap());
		config.set("Dir::Cache::pkgcache", "");
		config.set("Dir::Cache::srcpkgcache", "");
		config.set("Acquire::Languages", "none");

		let cache = new_cache!().unwrap();
		cache.update(&mut AcquireProgress::quiet()).unwrap();

		let cache = new_cache!().unwrap();
		assert!(cache.get("rust-apt-release-fallback-canary").is_some());
	}

	#[test]
	fn package_files_describe_and_priority() {
		let cache = new_cache!().unwrap();

		let mut saw_describable = false;
		for file in cache.package_files() {
			let desc = file.index_file().describe(true);
			if desc.trim().is_empty() {
				continue;
			}

			let _ = file.priority();
			saw_describable = true;
			break;
		}

		assert!(saw_describable);
	}

	#[test]
	fn version_priority_with_files_matches_default() {
		let cache = new_cache!(&[common::cache_file("Packages")]).unwrap();
		let pkg = cache.get("apt").unwrap();
		let cand = pkg.candidate().unwrap();

		assert_eq!(cand.priority_with_files(true), cand.priority());

		let _ = cand.priority_with_files(false);
	}

	#[test]
	fn version_phased_update_percentage_from_record() {
		let temp_dir = std::env::temp_dir().join(format!(
			"rust-apt-phased-{}-{}",
			std::process::id(),
			std::time::SystemTime::now()
				.duration_since(std::time::UNIX_EPOCH)
				.unwrap()
				.as_nanos()
		));
		std::fs::create_dir(&temp_dir).unwrap();

		let packages_path = temp_dir.join("Packages");
		std::fs::write(
			&packages_path,
			concat!(
				"Package: phased-pkg\n",
				"Version: 1.0\n",
				"Architecture: all\n",
				"Maintainer: Tests <tests@example.com>\n",
				"Filename: ./phased-pkg_1.0_all.deb\n",
				"Size: 0\n",
				"Phased-Update-Percentage: 42\n",
				"Description: Package with phasing\n",
				" This is only used for testing.\n",
				"\n",
				"Package: normal-pkg\n",
				"Version: 1.0\n",
				"Architecture: all\n",
				"Maintainer: Tests <tests@example.com>\n",
				"Filename: ./normal-pkg_1.0_all.deb\n",
				"Size: 0\n",
				"Description: Package without phasing\n",
				" This is only used for testing.\n",
			),
		)
		.unwrap();

		{
			let cache = new_cache!(&[packages_path.to_str().unwrap()]).unwrap();

			let phased = cache.get("phased-pkg").unwrap().candidate().unwrap();
			assert_eq!(phased.phased_update_percentage(), Some(42));

			let normal = cache.get("normal-pkg").unwrap().candidate().unwrap();
			assert_eq!(normal.phased_update_percentage(), None);
		}

		std::fs::remove_dir_all(temp_dir).unwrap();
	}

	#[test]
	fn pinned_packages_lists_configured_pins() {
		struct ResetConfig;
		impl Drop for ResetConfig {
			fn drop(&mut self) { Config::new().reset(); }
		}

		let _reset = ResetConfig;

		let prefs_path = std::env::temp_dir().join(format!(
			"rust-apt-prefs-{}-{}.pref",
			std::process::id(),
			std::time::SystemTime::now()
				.duration_since(std::time::UNIX_EPOCH)
				.unwrap()
				.as_nanos()
		));

		std::fs::write(
			&prefs_path,
			"Package: dep-pkg1\nPin: version 0.0.2\nPin-Priority: 1001\n",
		)
		.unwrap();

		let config = Config::new();
		config.set("Dir::Etc::preferences", prefs_path.to_str().unwrap());
		config.set("Dir::Etc::preferencesparts", "");

		let cache = new_cache!(&[common::cache_file("Packages")]).unwrap();
		let pinned = cache
			.pinned_packages()
			.any(|pin| pin.name == "dep-pkg1" && pin.version == "0.0.2" && pin.priority == 1001);

		std::fs::remove_file(&prefs_path).unwrap();

		assert!(pinned);
	}

	#[test]
	fn empty_deps() {
		// This would fail before https://gitlab.com/volian/rust-apt/-/merge_requests/29
		let cache = new_cache!().unwrap();
		let sort = PackageSort::default();

		// Iterate through all of the package and versions
		for pkg in cache.packages(&sort) {
			for version in pkg.versions() {
				// Call depends_map to check for panic on null dependencies.
				version.depends_map();
			}
		}
	}

	#[test]
	fn parent_pkg() {
		let cache = new_cache!().unwrap();
		let pkg = cache.get("apt").unwrap();
		let version = pkg.versions().next().unwrap();
		let parent = version.parent();
		assert_eq!(pkg.index(), parent.index())
	}

	#[test]
	fn get_version() {
		let cache = new_cache!().unwrap();
		let pkg = cache.get("apt").unwrap();

		// The candidate for apt surely exists.
		let cand = pkg.candidate().unwrap();
		assert!(pkg.get_version(cand.version()).is_some());

		// I sure hope this doesn't exist.
		assert!(pkg.get_version("9.0.0.1").is_none());
	}

	#[test]
	fn all_packages() {
		let cache = new_cache!().unwrap();
		let sort = PackageSort::default();

		// All real packages should not be empty.
		assert!(cache.packages(&sort).next().is_some());
		for pkg in cache.packages(&sort) {
			// impl display??
			// println!("{pkg}")
			println!("{}:{}", pkg.name(), pkg.arch())
		}
	}

	#[test]
	fn descriptions() {
		let cache = new_cache!(&[common::cache_file("Packages")]).unwrap();

		let pkg = cache.get("dep-pkg1").unwrap();
		let cand = pkg.candidate().unwrap();

		// `dep-pkg1` is a test package with a short and multi-line long
		// description.
		let summary = cand.summary().unwrap();
		let description = cand.description().unwrap();
		assert_ne!(summary, description);
	}

	// This should not segfault, but has in the past.
	// See https://gitlab.com/volian/rust-apt/-/issues/28
	#[test]
	fn no_description() {
		let cache = new_cache!(&[common::cache_file("no-description_0.0.1.deb")]).unwrap();

		let pkg = cache.get("no-description").unwrap();
		let cand = pkg.candidate().unwrap();
		if let Some(desc) = cand.description() {
			println!("{desc}");
		}
	}

	#[test]
	fn version_uris() {
		let _config = use_package_fixture_repository();
		let cache = new_cache!().unwrap();
		let pkg = cache.get("apt").unwrap();
		// Only test the candidate.
		// It's possible for the installed version to have no uris
		let cand = pkg.candidate().unwrap();
		assert!(cand.uris().next().is_some());
		dbg!(cand.uris().collect::<Vec<_>>());
	}

	#[test]
	fn depcache_marked() {
		let cache = new_cache!().unwrap();
		let pkg = cache.get("apt").unwrap();
		assert!(!pkg.marked_install());
		assert!(!pkg.marked_upgrade());
		assert!(!pkg.marked_delete());
		assert!(pkg.marked_keep());
		assert!(!pkg.marked_downgrade());
		assert!(!pkg.marked_reinstall());
		assert!(!pkg.is_now_broken());
		assert!(!pkg.is_inst_broken());
	}

	#[test]
	fn hashes() {
		let cache = new_cache!(&["tests/files/records/Packages"]).unwrap();
		let version = cache
			.get("rust-apt-record-fixture")
			.unwrap()
			.get_version("1.0")
			.unwrap();
		let sha256 = "ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb";
		assert_eq!(version.sha256().unwrap(), sha256);
		assert_eq!(version.hash("sha256").unwrap(), sha256);
		assert!(version.sha512().is_none());
		assert_eq!(
			version.hash("md5sum").unwrap(),
			"0cc175b9c0f1b6a831c399e269772661"
		);
		assert_eq!(
			version.hash("sha1").unwrap(),
			"86f7e437faa5a7fce15d1ddcb9eaeaea377667b8"
		);
	}

	#[test]
	fn shortname() {
		let cache = new_cache!().unwrap();
		let sort = PackageSort::default();
		for pkg in cache.packages(&sort) {
			assert!(!pkg.name().contains(':'))
		}
	}

	#[test]
	fn depends() {
		let _config = use_package_fixture_repository();
		let cache = new_cache!().unwrap();

		let pkg = cache.get("apt").unwrap();
		let cand = pkg.candidate().unwrap();
		// Apt candidate should have dependencies
		for deps in cand.dependencies().unwrap() {
			for dep in deps.iter() {
				// Apt Dependencies should have targets
				assert!(!dep.all_targets().is_empty());
			}
		}
		assert!(cand.recommends().is_some());
		assert!(cand.suggests().is_some());
		// TODO: Add these as methods
		assert!(cand.get_depends(&DepType::Replaces).is_some());
		// This test seems to work on Debian Sid desktop systems, but not in a
		// Debian Sid Docker container (and potentially other distros too).
		// Leaving this commented out until a solution is found.
		// assert!(cand.get_depends("Conflicts").is_some());
		assert!(cand.get_depends(&DepType::DpkgBreaks).is_some());

		// This part is basically just formatting an apt depends String
		// Like you would see in `apt show`
		let mut dep_str = String::new();
		dep_str.push_str("Depends: ");
		dbg!(cand.depends_map().get(&DepType::Depends).unwrap());
		for dep in cand.depends_map().get(&DepType::Depends).unwrap() {
			if dep.is_or() {
				let mut or_str = String::new();
				let total = dep.len() - 1;
				for (num, base_dep) in dep.iter().enumerate() {
					or_str.push_str(base_dep.name());
					if let Some(comp) = base_dep.comp_type() {
						let _ = write!(or_str, "({} {})", comp, base_dep.version().unwrap());
					}
					if num != total {
						or_str.push_str(" | ");
					} else {
						or_str.push_str(", ");
					}
				}
				dep_str.push_str(&or_str)
			} else {
				let lone_dep = dep.first();
				dep_str.push_str(lone_dep.name());

				if let Some(comp) = lone_dep.comp_type() {
					let _ = write!(dep_str, " ({} {})", comp, lone_dep.version().unwrap());
				}
				dep_str.push_str(", ");
			}
		}
		println!("{dep_str}");
	}

	#[test]
	fn test_hashmap() {
		let cache = new_cache!().unwrap();

		// clippy thinks that the package is mutable
		// But it only hashes the ID and you can't really mutate a version
		#[allow(clippy::mutable_key_type)]
		let mut pkg_map = HashMap::new();

		// clippy thinks that the version is mutable
		// But it only hashes the ID and you can't really mutate a version
		#[allow(clippy::mutable_key_type)]
		let mut ver_map = HashMap::new();

		let sort = PackageSort::default();

		// Iterate the package cache and add them to a hashmap
		for pkg in cache.packages(&sort) {
			let value = pkg.arch().to_string();
			pkg_map.insert(pkg, value);
		}

		// Iterate the package map and add all the candidates into a hashmap
		for pkg in pkg_map.keys() {
			if let Some(cand) = pkg.candidate() {
				let value = cand.arch().to_string();
				ver_map.insert(cand, value);
			}
		}
		// Doesn't need an assert. It won't compile
		// if the structs can't go into a hashmap
	}

	#[test]
	fn debug_interfaces() {
		let cache = new_cache!().unwrap();
		let pkg = cache.get("apt").unwrap();
		println!("{pkg:?}");
		println!("{pkg:#?}");

		let cand = pkg.candidate().unwrap();
		println!("{cand:?}");
		println!("{cand:#?}");

		for dep_vec in cand.depends_map().values() {
			for dep in dep_vec {
				println!("{dep:#?}");
			}
		}

		let pkg = cache.get("python3:any").unwrap();
		for provider in pkg.provides() {
			println!("{provider:#?}")
		}
	}

	#[test]
	fn display_interfaces() {
		let cache = new_cache!().unwrap();
		let pkg = cache.get("apt").unwrap();

		println!("{pkg}");

		let cand = pkg.candidate().unwrap();
		println!("{cand}");

		for dep_vec in cand.depends_map().values() {
			for dep in dep_vec {
				println!("{dep}");
			}
		}

		let pkg = cache.get("python3:any").unwrap();
		for provider in pkg.provides() {
			println!("{provider}")
		}
	}

	#[test]
	fn parent_dep() {
		let cache = new_cache!().unwrap();
		let sort = PackageSort::default();

		for pkg in cache.packages(&sort) {
			// Iterate over the reverse depends
			// Iterating rdepends could segfault.
			// See: https://gitlab.com/volian/rust-apt/-/merge_requests/36
			for deps in pkg.rdepends().values() {
				for dep in deps {
					let base_dep = dep.first();
					// Reverse Dependencies always have a version
					base_dep.version().unwrap();
				}
			}

			// There should be a candidate to iterate its regular deps
			if let Some(cand) = pkg.candidate() {
				if let Some(deps) = cand.dependencies() {
					for dep in &deps {
						let base_dep = dep.first();
						// Regular deps do not always have a version
						base_dep.version();
					}
				}
			}
		}
	}

	#[test]
	fn provides_list() {
		let cache = new_cache!().unwrap();
		let pkg = cache.get("apt").unwrap();
		let cand = pkg.candidate().unwrap();
		let provides_list: Vec<_> = cand.provides().collect();

		assert!(provides_list.len() == 1);
		// 'apt' seems to always provide for 'apt-transport-https' at APT's
		// version. If it ever doesn't, this test will break.
		let provide = provides_list.first().unwrap();
		assert!(provide.name() == "apt-transport-https");
		assert!(provide.version_str().unwrap() == cand.version());
	}

	// This Test is for https://gitlab.com/volian/rust-apt/-/issues/24
	// TODO: refactor and enable this test so it can run in the CI to make sure
	// we don't regress. We need to get the lists dir from the apt config, and
	// then maybe pick a random InRelease file Back that up, do the editing and
	// then restore it at the end of the test. cache.packages should be an
	// error and not segfault.
	//
	// #[test]
	// fn test_segfault() {
	// 	use std::io::Write;

	// 	let mut f = std::fs::OpenOptions::new()
	// 		.write(true)
	// 		.append(true)
	// 		.open("/var/lib/apt/lists/deb.debian.org_debian_dists_sid_InRelease")
	// 		.unwrap();

	// 	f.write_all(b"\ndsadasdasdas\n").unwrap();
	// 	f.flush().unwrap();

	// 	drop(f);

	// 	let cache = new_cache!().unwrap();

	// 	let sort = PackageSort::default();

	// assert!(cache.packages(&sort).is_err())

	/// This test is tied pretty closely to the currently available versions in
	/// the Ubuntu/Debian repos. Keep it fixture-based to avoid drift.
	#[test]
	fn rev_provides_list() {
		let cache = new_cache!(&[common::cache_file("Packages")]).unwrap();
		let dep_pkg = cache.get("dep-pkg1").unwrap();
		let dep_ver = dep_pkg.candidate().unwrap();
		let virt = cache.get("rust-apt-test-virtual").unwrap();

		{
			let mut providers = virt.provides().filter(|p| match p.version_str() {
				Err(_) => false,
				Ok(version) => version == dep_ver.version(),
			});

			let provider = providers.next().unwrap();
			assert!(providers.next().is_none());

			assert_eq!(provider.package().name(), "dep-pkg1");
			assert_eq!(provider.version_str().unwrap(), dep_ver.version());
		}

		{
			let mut providers = virt.provides().filter(|p| match p.version_str() {
				Err(_) => false,
				Ok(version) => version == "50000000000.0.0",
			});
			assert!(providers.next().is_none());
		}
	}

	#[test]
	fn sources() {
		let cache = new_cache!().unwrap();

		let uris: UniquePtr<CxxVector<ItemDesc>>;

		let acquire = unsafe { create_acquire() };
		cache.get_indexes(&acquire);

		// If the source lists don't exists there is problems.
		uris = unsafe { acquire.uris() };
		assert!(!uris.is_empty());
		// This is an example of why the uri function is unsafe.
		// uncommenting drop will cause it to SIBABRT
		// drop(acquire);

		for item in uris.iter() {
			println!("{} = {}", item.uri(), item.owner().dest_file())
		}
	}

	#[test]
	fn cache_count() {
		let cache = new_cache!().unwrap();
		match cache.depcache().disk_size() {
			DiskSpace::Require(num) => {
				assert_eq!(num, 0);
			},
			DiskSpace::Free(num) => {
				panic!("Whoops it should be 0, not {num}.");
			},
		}
	}

	#[test]
	fn test_unit_str() {
		let testcase = [
			(1649267441664_u64, "1.50 TiB", "1.65 TB"),
			(1610612736_u64, "1.50 GiB", "1.61 GB"),
			(1572864_u64, "1.50 MiB", "1.57 MB"),
			(1536_u64, "1.50 KiB", "1.54 KB"),
			(1024_u64, "1024 B", "1.02 KB"),
			(1_u64, "1 B", "1 B"),
		];

		for (num, binary, decimal) in testcase {
			assert_eq!(binary, unit_str(num, NumSys::Binary));
			assert_eq!(decimal, unit_str(num, NumSys::Decimal));
		}
	}

	#[test]
	// This test relies on the version of 'apt' being higher than 'dpkg'.
	fn version_comparisons() {
		let cache = new_cache!().unwrap();
		let apt = cache.get("apt").unwrap();
		let dpkg = cache.get("dpkg").unwrap();

		let apt_ver = apt.candidate().unwrap();
		let dpkg_ver = dpkg.candidate().unwrap();

		assert!(apt_ver > dpkg_ver);
		assert!(dpkg_ver < apt_ver);
		assert!(apt_ver != dpkg_ver);
	}

	#[test]
	// This test is fixture-based to avoid relying on distro packages existing.
	fn good_resolution() {
		let cache = new_cache!(&[common::cache_file("Packages")]).unwrap();
		let pkg = cache.get("dep-pkg2").unwrap();

		pkg.mark_install(true, true);
		pkg.protect();
		cache.resolve(false).unwrap();

		let dep = cache.get("dep-pkg1").unwrap();
		assert!(dep.marked_install());
		assert_eq!(dep.install_version().unwrap().version(), "0.0.2");
	}

	// For now `zeek` has broken dependencies so the resolver errors.
	// If this test fails, potentially find a reason.
	// TODO: Zeek seems to be gone, need to make a package just for testing this

	// #[test]
	// fn bad_resolution() {
	// 	let cache = new_cache!().unwrap();

	// 	let pkg = cache.get("zeek").unwrap();

	// 	pkg.mark_install(false, true);
	// 	pkg.protect();

	// 	assert!(cache.resolve(false).is_err());
	// }

	#[test]
	fn depcache_clear() {
		let cache = new_cache!().unwrap();
		let pkg = cache.get("apt").unwrap();

		pkg.mark_delete(true);

		assert!(pkg.marked_delete());

		cache.depcache().clear_marked().unwrap();
		assert!(!pkg.marked_delete());
	}

	#[test]
	fn origins() {
		let cache = new_cache!().unwrap();
		let apt = cache.get("apt").unwrap();
		let apt_ver = apt.candidate().unwrap();
		let pkg_files = apt_ver.package_files().collect::<Vec<_>>();

		// Package files should not be empty if we got a candidate from `apt`.
		assert!(!pkg_files.is_empty());

		for pkg_file in pkg_files {
			// Apt should have all of these blocks in the package file.
			assert!(pkg_file.filename().is_some());
			assert!(pkg_file.archive().is_some());

			println!("{}", pkg_file.filename().unwrap());

			if pkg_file.is_downloadable() {
				assert!(pkg_file.origin().is_some());
				assert!(pkg_file.codename().is_some());
				assert!(pkg_file.label().is_some());
				assert!(pkg_file.site().is_some());
				assert!(pkg_file.arch().is_some());
			}

			// These should be okay regardless.
			assert!(pkg_file.component().is_some());
			assert!(pkg_file.index_type().is_some());

			// Index should not be 0.
			assert_ne!(pkg_file.index(), 0);

			// Apt should likely be from a trusted repository.
			assert!(pkg_file.index_file().is_trusted());
			// Print it in case I want to see.
			// println!("{pkg_file}");
		}
	}

	#[test]
	fn depcache_install_ver() {
		let cache = new_cache!(&[
			common::cache_file("dep-pkg1_0.0.1.deb"),
			common::cache_file("dep-pkg1_0.0.2.deb"),
		])
		.unwrap();

		let pkg = cache.get("dep-pkg1").unwrap();
		pkg.mark_install(false, false);

		// This package is not installed, only marked
		assert!(pkg.installed().is_none());

		// This package is not installed
		// but this will return the version to be installed
		let install_ver = pkg.install_version().unwrap();

		// The version should match the latest because it's the default
		// candidate.
		assert!(install_ver.version() == "0.0.2");

		let old_ver = pkg.get_version("0.0.1").unwrap();
		old_ver.set_candidate();
		pkg.mark_install(false, false);

		let install_ver = pkg.install_version().unwrap();

		// Now it should match the old version we just marked.
		assert!(install_ver.version() == "0.0.1");
	}

	#[test]
	fn broken_pkgs() {
		let cache = new_cache!(&[common::cache_file("broken-or-dep_0.0.1.deb")]).unwrap();

		let pkg = cache.get("broken-or-dep").unwrap();

		// let config = Config::new();
		// config.set("Debug::pkgProblemResolver", "1");

		pkg.protect();
		pkg.mark_install(false, true);

		let expected = concat!(
			" broken-or-dep : Depends: not-exist (>= 3.6.1) but it is not installable or\n",
			"                          really-not-exist but it is not installable\n",
			"                 Depends: python3-not-exist but it is not installable\n",
		);

		let err = cache.resolve(false).unwrap_err();

		for pkg in cache.iter() {
			if let Some(broken) = show_broken_pkg(&cache, &pkg, false) {
				assert_eq!(broken, expected);
				println!("{broken}");
			}
		}
		println!("{err}");
	}
}
