use super::*;

fn t(s: &str) -> Span {
    Span::Text(s.to_string())
}

fn m(s: &str) -> Span {
    Span::Math(s.to_string())
}

fn shown(s: &str) -> Span {
    Span::Shown(s.to_string())
}

fn p(spans: &[Span]) -> Block {
    Block::Paragraph(spans.to_vec())
}

fn h(level: HeadingLevel, text: &str) -> Block {
    Block::Heading {
        level,
        text: text.to_string(),
    }
}

fn skip(s: &str) -> Block {
    Block::Skip(s.to_string())
}

#[test]
fn paragraphs_and_headings() {
    let html = r##"<body><section data-mw-section-id="0"><p>A <b>Turing machine</b> is a <a rel="mw:WikiLink" href="./Model_of_computation" title="Model of computation">mathematical model of computation</a>.</p>

<p>The machine operates on an infinite memory tape.</p>
<meta property="mw:PageProp/toc"/></section><section data-mw-section-id="1"><h2 id="Overview">Overview</h2>
<p>A Turing machine is an idealised model of a CPU.</p>
<section data-mw-section-id="2"><h3 id="Formal_definition">Formal definition</h3>
<p>Following Hopcroft and Ullman, a machine is a 7-tuple.</p>
<p> </p>
<section data-mw-section-id="3"><h4>Details</h4><p>Minor text.</p></section>
</section><section data-mw-section-id="4"><h3>Empty</h3></section></section></body>"##;
    assert_eq!(
        extract(Lang::En, html),
        vec![
            p(&[t(
                "A Turing machine is a mathematical model of computation."
            )]),
            p(&[t("The machine operates on an infinite memory tape.")]),
            h(HeadingLevel::Section, "Overview"),
            p(&[t("A Turing machine is an idealised model of a CPU.")]),
            h(HeadingLevel::Subsection, "Formal definition"),
            p(&[t("Following Hopcroft and Ullman, a machine is a 7-tuple.")]),
            p(&[t("Minor text.")]),
        ]
    );
}

#[test]
fn footnotes_dropped() {
    let html = r##"<body><section data-mw-section-id="0"><p>Cyanobacteria appeared later.<sup>[5a]</sup><sup about="#mwt34" class="mw-ref reference" id="cite_ref-8" rel="dc:references" typeof="mw:Extension/ref" data-mw='{"name":"ref","attrs":{},"body":{"id":"mw-reference-text-cite_note-8"}}'><a href="./Photosynthesis#cite_note-8" class="mw-selflink-fragment"><span class="mw-reflink-text"><span class="cite-bracket">[</span>7<span class="cite-bracket">]</span></span></a></sup> Plants need light,<sup class="reference nowrap" typeof="mw:Transclusion"><span title="Page: 128">: 128 </span></sup> not just soil.<sup class="noprint Inline-Template Template-Fact"><i>[<a rel="mw:WikiLink" href="./Wikipedia:Citation_needed"><span title="This claim needs references.">citation needed</span></a>]</i></sup></p></section></body>"##;
    assert_eq!(
        extract(Lang::En, html),
        vec![p(&[t(
            "Cyanobacteria appeared later. Plants need light, not just soil."
        )])]
    );
}

#[test]
fn math_inline() {
    let html = r##"<body><section data-mw-section-id="0"><p>In a right triangle the sides satisfy <math class="mwe-math-element mwe-math-element-inline" xmlns="http://www.w3.org/1998/Math/MathML" typeof="mw:Extension/math" data-mw='{"name":"math","attrs":{},"body":{"extsrc":"{\\displaystyle a^2 +  b^2 = c^2}"}}'><mrow><msup><mi>a</mi><mn>2</mn></msup></mrow></math> for every<math class="mwe-math-element mwe-math-element-inline" typeof="mw:Extension/math" data-mw='{"name":"math","attrs":{},"body":{"extsrc":"c"}}'><mi>c</mi></math>.</p></section></body>"##;
    assert_eq!(
        extract(Lang::En, html),
        vec![p(&[
            t("In a right triangle the sides satisfy "),
            m("a^2 + b^2 = c^2"),
            t(" for every"),
            m("c"),
            t("."),
        ])]
    );
}

#[test]
fn math_display() {
    let html = r##"<body><section data-mw-section-id="0"><p>sometimes called the <b>Pythagorean equation</b>:
<math class="mwe-math-element mwe-math-element-block" display="block" typeof="mw:Extension/math" data-mw='{"name":"math","attrs":{"display":"block"},"body":{"extsrc":"a^2 + b^2 = c^2 ."}}'><mrow><mi>a</mi></mrow></math>
The theorem is named for Pythagoras.</p>
<p>Daraus folgt</p>
<dl><dd><math typeof="mw:Extension/math" data-mw='{"body":{"extsrc":"x = 1"}}'></math></dd><dd> <math typeof="mw:Extension/math" data-mw='{"body":{"extsrc":"{\\displaystyle y = 2}"}}'></math></dd></dl>
<dl><dd><math class="mwe-math-element mwe-math-element-inline" typeof="mw:Extension/math" data-mw='{"name":"math","attrs":{},"body":{"extsrc":"c = \\sqrt{a^2 + b^2}"}}'><mi>c</mi></math>.</dd></dl>
</section></body>"##;
    assert_eq!(
        extract(Lang::De, html),
        vec![
            p(&[t("sometimes called the Pythagorean equation:")]),
            skip("a^2 + b^2 = c^2 ."),
            p(&[t("The theorem is named for Pythagoras.")]),
            p(&[t("Daraus folgt")]),
            skip("x = 1\ny = 2"),
            skip("c = \\sqrt{a^2 + b^2}"),
        ]
    );
}

#[test]
fn runs_across_links() {
    let html = r##"<body><section data-mw-section-id="0"><p>Between <a rel="mw:WikiLink" href="./1990" title="1990">1990</a>–<a rel="mw:WikiLink" href="./2000" title="2000">2000</a> the
   rate   of energy captured was about 130<span typeof="mw:Entity"> </span><a rel="mw:WikiLink" href="./Terawatts" title="Terawatts">terawatts</a>
(<i>TW</i>) — or “more”, by the letter <i>ω</i>, 10<sup>−8</sup> and <i>a</i><sup>2</sup>.<sup> </sup></p></section></body>"##;
    assert_eq!(
        extract(Lang::En, html),
        vec![p(&[
            t(
                "Between 1990-2000 the rate of energy captured was about 130 terawatts (TW) - or \"more\", by the letter "
            ),
            shown("ω"),
            t(", 10^-8 and a^2."),
        ])]
    );
}

#[test]
fn code() {
    let html = r##"<body><section data-mw-section-id="0"><p>Die Berechnung des Kreisumfangs mittels</p>
<div class="mw-highlight mw-highlight-lang-text mw-content-ltr" dir="ltr" typeof="mw:Extension/syntaxhighlight" data-mw='{"name":"syntaxhighlight","attrs":{"lang":"text"},"body":{"extsrc":"\npi = 3.14159\nu  = 2 * pi * r\n"}}'><pre><span></span>pi = 3.14159
u  = 2 * pi * r
</pre></div>
<p>kann ein Compiler zu <code class="mw-highlight mw-highlight-lang-text" typeof="mw:Extension/syntaxhighlight">u = 6.28318 * r</code> auswerten.</p>
<pre> funktion quicksort(links, rechts)
     falls links &lt; rechts dann
         <b>ende</b><br/>     <b>ende</b><br/>
 ende</pre>
</section></body>"##;
    assert_eq!(
        extract(Lang::De, html),
        vec![
            p(&[t("Die Berechnung des Kreisumfangs mittels")]),
            skip("pi = 3.14159\nu  = 2 * pi * r"),
            p(&[t("kann ein Compiler zu u = 6.28318 * r auswerten.")]),
            skip(
                "funktion quicksort(links, rechts)\n    falls links < rechts dann\n        ende\n    ende\n\nende"
            ),
        ]
    );
}

#[test]
fn dropped() {
    let html = r##"<body><section data-mw-section-id="0"><div role="note" class="hatnote navigation-not-searchable">This article is about software. For the manga, see <a href="./Compiler_(manga)"><i>Compiler</i> (manga)</a>.</div>
<table class="infobox"><tbody><tr><td>Infobox text</td></tr></tbody></table>
<style typeof="mw:Extension/templatestyles">.mw-parser-output .x{color:red}</style>
<figure class="mw-default-size" typeof="mw:File/Thumb"><a href="./File:Compiler.svg"><img src="//x/Compiler.png"/></a><figcaption>A diagram</figcaption></figure>
<p>Kept paragraph.</p>
<ul><li>A list item</li></ul><ol><li>Another</li></ol>
<div role="presentation"><div><p>Primordial From decay</p></div></div>
<table class="wikitable"><tbody><tr><td>Cell</td></tr></tbody></table>
<div class="navbox-styles"><style>.navbox{}</style></div><div role="navigation" class="navbox"><table><tbody><tr><td>Navbox</td></tr></tbody></table></div>
</section></body>"##;
    assert_eq!(extract(Lang::En, html), vec![p(&[t("Kept paragraph.")])]);
}

#[test]
fn trailing_sections() {
    let en = r##"<body><section data-mw-section-id="0"><p>Lead.</p></section><section data-mw-section-id="1"><h2 id="History">History</h2><p>Body.</p></section><section data-mw-section-id="2"><h2 id="See_also">See also</h2><ul><li><a href="./Interpreter">Interpreter</a></li></ul></section><section data-mw-section-id="3"><h2 id="References">References</h2><p>Aho, Alfred V. (2006).</p></section><section data-mw-section-id="4"><h2 id="Further_reading">Further reading</h2><p>Gone.</p></section></body>"##;
    assert_eq!(
        extract(Lang::En, en),
        vec![
            p(&[t("Lead.")]),
            h(HeadingLevel::Section, "History"),
            p(&[t("Body.")]),
        ]
    );
    let de = r##"<body><section data-mw-section-id="0"><p>Einleitung.</p></section><section data-mw-section-id="1"><h2 id="Geschichte">Geschichte</h2><p>Text.</p></section><section data-mw-section-id="2"><h2 id="Literatur">Literatur</h2><p>Alfred V. Aho: Compilers.</p></section><section data-mw-section-id="3"><h2 id="Weblinks">Weblinks</h2><p>Weg.</p></section><section data-mw-section-id="4"><h2 id="Einzelnachweise"> einzelnachweise </h2><p>Weg.</p></section></body>"##;
    assert_eq!(
        extract(Lang::De, de),
        vec![
            p(&[t("Einleitung.")]),
            h(HeadingLevel::Section, "Geschichte"),
            p(&[t("Text.")]),
        ]
    );
}

#[test]
fn junk() {
    let html = r##"<body><section data-mw-section-id="0"><p><b>Deoxyribonucleic acid</b> (<span class="ext-phonos" typeof="mw:Extension/phonos"><span class="ext-phonos-PhonosButton"><a role="button"><span class="oo-ui-labelElement-label">pronunciation</span></a></span><sup class="ext-phonos-attribution noexcerpt navigation-not-searchable"><a href="./File:X.ogg">ⓘ</a></sup></span>; <b>DNA</b>) is a polymer, for {WJ}<math class="mwe-math-element mwe-math-element-inline" typeof="mw:Extension/math" data-mw='{"name":"math","attrs":{},"body":{"extsrc":"n"}}'><mi>n</mi></math>{WJ} strands.</p>
<p><b>Irreversible Mischung</b></p>
<blockquote class="templatequote"><p>...an unlimited memory capacity.</p></blockquote><div class="templatequotecite"><p style="display: inline;">— Turing 1948</p></div>
<div class="floatright"><table><tbody><tr><td>H</td></tr></tbody></table><p>32 columns</p></div>
<dl><dd>1<b>A</b>1</dd></dl>
<dl><dt>Native Compiler</dt><dd>Compiler, der den Zielcode erzeugt.</dd></dl>
<p>( ) ω</p>
</section></body>"##
        .replace("{WJ}", "\u{2060}");
    assert_eq!(
        extract(Lang::En, &html),
        vec![p(&[
            t("Deoxyribonucleic acid (DNA) is a polymer, for "),
            m("n"),
            t(" strands."),
        ])]
    );
}
