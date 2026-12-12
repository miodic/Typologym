# Contributing texts

The text library is a set of domains under `corpus/`, one directory per domain.
To add texts, add a domain directory, or add files to an existing domain.

## Layout

    corpus/<domain>/domain.toml      the domain: name, description, license, topics
    corpus/<domain>/de/<slug>.txt    one German text per file
    corpus/<domain>/en/<slug>.txt    one English text per file

A domain id and a topic id are 1 to 32 characters of lowercase ASCII letters, digits, and `-`.
The directory name equals the domain's `id`.
A domain may offer only one language.

## domain.toml

    id = "poetry"
    license = "CC0 1.0"
    license_url = "https://creativecommons.org/publicdomain/zero/1.0/"

    [name]
    de = "Gedichte"
    en = "Poems"

    [description]
    de = "Gedichte, deren Urheberrecht abgelaufen ist."
    en = "Poems whose copyright has expired."

    [[topics]]
    id = "ballads"
    name = { de = "Balladen", en = "Ballads" }

The library lists the topics in file order.

## Text files

A text file is UTF-8 and starts with a header of `key: value` lines in this order, followed by one blank line:

    title: Der Erlkönig
    qid: Q1
    lang: de
    topic: ballads
    revision: 1
    url: https://example.org/erlkoenig
    license: CC0 1.0

- `qid` is `Q` followed by a number, unique per language inside the domain; both language versions of one text share it. In the Wikipedia domain it is the Wikidata id.
- `topic` is one that `domain.toml` declares.
- `revision` is a number; raise it whenever the text changes, because bests and leaderboards count only attempts on the current revision.

After the header come blocks, separated by one blank line:

    A paragraph is exactly one line.

    # A section heading

    ## A subsection heading

    ~~~
    a block the game shows and the player does not type,
    such as code or a displayed formula
    ~~~

Inside a paragraph:

- `$...$` is a formula the player types as LaTeX, for example `$a^2 + b^2 = c^2$`.
- `{...}` is text the game shows and the player skips, for example characters a keyboard cannot type: `{π}`.
- A backslash escapes `$`, `{`, `}`, and `\`, and a `#` or `~` at the start of a paragraph.

Only use characters a player can type outside `{...}`: printable ASCII, plus `ä ö ü Ä Ö Ü ß` in German texts.
The game cuts passages from the blocks: short is the first paragraph, medium is everything before the first heading, long continues to a section end, and marathon is the whole text.

## Copyright

Every text in the corpus is published with this repository, so you may only add texts whose license allows that.
The texts keep their own license, separate from the MIT/Apache license of the code.

Acceptable:

- Public domain texts, for example works whose authors died more than 70 years ago. Check the rule of the country, because the term differs between countries.
- Texts under CC0, CC BY, or CC BY-SA, such as Wikipedia articles (CC BY-SA 4.0).
- Texts you wrote yourself, contributed under CC0 or CC BY 4.0.

Not acceptable:

- Copyrighted texts without such a license: books, news articles, song lyrics, and text copied from other websites.
- Licenses with NC (non-commercial only) or ND (no derivatives). The corpus adapts every text, for example dashes and quotes become typable characters, and that is a derivative.
- Translations of a text you may not use yourself, because a translation is a derivative too.

Each file's header names the source in `url` and the license in `license`, which also gives the attribution that CC BY and CC BY-SA require.
A domain with a license other than CC BY-SA 4.0 adds the license text as `corpus/<domain>/LICENSE`.
When in doubt, open an issue before you add the texts.

## Where to find the code

- Text format, parser, and writer: `crates/corpus/src/format.rs`, with the data types in `crates/corpus/src/article.rs`.
- Domain and topic ids and the manifest types: `crates/corpus/src/domain.rs`.
- Passage cutting: `crates/corpus/src/passage.rs`.
- Typable characters and the adaptation rules: `crates/corpus/src/lib.rs` (`Lang::is_typable`) and `crates/corpus/src/adapt.rs`.
- Loading of `corpus/` and validation at startup: `crates/server/src/corpus_index.rs`.
- The Wikipedia fetcher that writes the `wikipedia` domain: `crates/fetch`.

## Checking a contribution

The server refuses to start when a file or a manifest is invalid, and names the file and the line:

    cd crates/web && trunk build --release && cd ../..
    cargo run -p server -- --corpus-dir corpus --problems-dir problems --site-dir crates/web/dist --data-dir /tmp/typologym-check

Coding problems have their own format, described in `problems/README.md`.
