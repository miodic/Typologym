# The Typologym corpus

The texts in this directory are adapted from articles of the German and the English Wikipedia.
They are licensed under the Creative Commons Attribution-ShareAlike 4.0 International license (CC BY-SA 4.0), whose legal code is in `LICENSE`.
This license covers the texts in `de/` and `en/` only, and the code of Typologym keeps its own license.

## Files

`sources.txt` lists the articles, one per line, as `topic: English title`.
The German article is the one that the English article links to.
Each article has one file per language, `de/<slug>.txt` and `en/<slug>.txt`, where the slug is the English title in lowercase with `-` for spaces.
The header of each file names the title of the source article, its Wikidata id, its language, its topic, the revision the text was taken from, the URL of the article, and the license.

## What the adaptation changes

The fetcher keeps the introduction, the sections and subsections, and their paragraphs.
It drops tables, lists, figures, infoboxes, navigation boxes, quotations, footnote markers, and the trailing sections such as References, See also, Einzelnachweise, and Weblinks.
Program code and displayed formulas stay as blocks that the game shows and the player does not type, and inline formulas stay as LaTeX.
Typographic characters become characters a player can type: dashes become `-`, curly quotes become straight quotes, `…` becomes `...`, a letter with a diacritic becomes its base letter, and a superscript is written after `^`.
A German text keeps `ä`, `ö`, `ü`, and `ß`.
Any other character that a keyboard cannot type stays visible in the text, and the player skips it.

## Updating

Edit `sources.txt`, then run the fetcher from the repository root:

    cargo run -p fetch --release

It fetches only the articles whose revision changed since the committed file, and leaves the other files untouched.
After a change to the extraction or the adaptation, run it with `--force`, which fetches and rewrites every file:

    cargo run -p fetch --release -- --force

Review the diff and commit it.
