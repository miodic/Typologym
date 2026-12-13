use std::fs;
use std::path::PathBuf;

use corpus::{Block, Lang};

fn domain_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../corpus/wikipedia")
}

#[test]
fn every_source_has_a_parsing_file_per_language() {
    let dir = domain_dir();
    let domain =
        fetch::parse_domain(&fs::read_to_string(dir.join("domain.toml")).unwrap()).unwrap();
    assert_eq!(domain.id.as_str(), "wikipedia");
    let sources = fetch::parse_sources(
        &fs::read_to_string(dir.join("sources.txt")).unwrap(),
        &domain,
    )
    .unwrap();
    assert!(!sources.is_empty());
    for source in &sources {
        let mut qids = Vec::new();
        for lang in Lang::ALL {
            let path = dir
                .join(lang.as_str())
                .join(format!("{}.txt", source.slug()));
            let text =
                fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
            let article =
                corpus::parse(&text).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
            assert_eq!(article.header.lang, lang, "{}", path.display());
            assert_eq!(article.header.topic, source.topic, "{}", path.display());
            assert_eq!(
                article.header.license,
                corpus::CC_BY_SA_4_0,
                "{}",
                path.display()
            );
            assert!(
                matches!(article.blocks.first(), Some(Block::Paragraph(_))),
                "{} does not open with its introduction",
                path.display()
            );
            qids.push(article.header.qid);
        }
        assert!(
            qids.windows(2).all(|pair| pair[0] == pair[1]),
            "{}",
            source.title
        );
    }
}

#[test]
fn geography_index_names_one_item_per_line() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../corpus/geography");
    let domain =
        fetch::parse_domain(&fs::read_to_string(dir.join("domain.toml")).unwrap()).unwrap();
    assert_eq!(domain.id.as_str(), "geography");
    assert_eq!(domain.topics.len(), 18);
    let sources = fetch::parse_sources(
        &fs::read_to_string(dir.join("sources.txt")).unwrap(),
        &domain,
    )
    .unwrap();
    let mut qids = std::collections::HashSet::new();
    for source in &sources {
        let qid = source
            .qid
            .unwrap_or_else(|| panic!("{} has no Wikidata id", source.title));
        assert!(qids.insert(qid), "{qid} appears twice");
    }
    for topic in &domain.topics {
        assert!(
            sources.iter().any(|source| source.topic == topic.id),
            "{} has no source",
            topic.id
        );
    }
}

#[test]
fn remote_candidates_add_new_files_to_the_wikipedia_domain() {
    let dir = domain_dir();
    let domain =
        fetch::parse_domain(&fs::read_to_string(dir.join("domain.toml")).unwrap()).unwrap();
    let known = fetch::parse_sources(
        &fs::read_to_string(dir.join("sources.txt")).unwrap(),
        &domain,
    )
    .unwrap();
    let remote = fetch::parse_sources(
        &fs::read_to_string(dir.join("sources-remote.txt")).unwrap(),
        &domain,
    )
    .unwrap();
    assert!(!remote.is_empty());
    let known: std::collections::HashSet<String> = known
        .iter()
        .map(|source| source.slug().to_string())
        .collect();
    for source in &remote {
        assert!(source.qid.is_some(), "{} has no Wikidata id", source.title);
        assert!(
            !known.contains(source.slug()),
            "{} is in sources.txt",
            source.title
        );
    }
}
