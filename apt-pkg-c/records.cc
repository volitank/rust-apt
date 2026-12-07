#include <apt-pkg/metaindex.h>
#include <apt-pkg/tagfile.h>
#include <apt-pkg/versionmatch.h>
#include "cache.h"
#include "rust-apt/src/records.rs.h"

rust::Vec<BuildDependency> SourceParser::build_dependencies(bool arch_only) const {
	std::vector<pkgSrcRecords::Parser::BuildDepRec> dependencies;
	if (!ptr->BuildDepends(dependencies, arch_only, false)) {
		_error->Error("Unable to parse build dependencies for %s", ptr->Package().c_str());
	}
	handle_errors();
	rust::Vec<BuildDependency> result;
	for (auto const& dep : dependencies) {
		result.push_back(
			BuildDependency{
				dep.Package, dep.Version, pkgCache::CompTypeDeb(dep.Op),
				static_cast<BuildDepType>(dep.Type), (dep.Op & pkgCache::Dep::Or) != 0
			}
		);
	}
	return result;
}

SourceRecord source_record_from_file(str path, bool arch_only) {
	pkgSourceList list;
	if (!list.AddVolatileFile(std::string(path))) {
		_error->Error("Unable to read source file %s", std::string(path).c_str());
	}
	handle_errors();
	for (auto const index : list.GetVolatileFiles()) {
		std::unique_ptr<pkgSrcRecords::Parser> parser(index->CreateSrcParser());
		handle_errors();
		if (parser != nullptr) {
			auto package = parser->Package();
			if (package.empty()) {
				// Local control files use Source rather than the index's Package field.
				auto text = parser->AsStr();
				text += "\n\n";
				pkgTagSection section;
				if (!section.Scan(text.data(), text.size())) {
					throw std::runtime_error("Unable to parse local source record");
				}
				package = section.FindS("Source");
			}
			if (package.empty()) { throw std::runtime_error("Source field is missing"); }
			return SourceRecord{
				package, parser->Version(), SourceParser(parser.get()).build_dependencies(arch_only)
			};
		}
	}
	throw std::runtime_error("File does not contain a source package: " + std::string(path));
}

bool source_matches_release(const PkgCacheFile& cache, const SourceParser& parser, str release) {
	auto const list = cache.unconst()->GetSourceList();
	for (auto const source : *list) {
		for (auto const index : *source->GetIndexFiles()) {
			if (index == &parser.ptr->Index()) {
				auto file = source->FindInCache(*cache.unconst()->GetPkgCache(), false);
				return file.end() || pkgVersionMatch(std::string(release), pkgVersionMatch::Release)
										 .FileMatch(file);
			}
		}
	}
	return true;
}
