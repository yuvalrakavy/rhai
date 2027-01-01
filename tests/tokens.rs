use rhai::{Engine, ParseErrorType, INT};

#[test]
fn test_tokens_disabled() {
    let mut engine = Engine::new();

    engine.disable_symbol("if"); // disable the 'if' keyword

    assert!(matches!(
        engine
            .compile("let x = if true { 42 } else { 0 };")
            .unwrap_err()
            .err_type(),
        ParseErrorType::Reserved(err) if err == "if"
    ));

    engine.disable_symbol("+="); // disable the '+=' operator

    assert_eq!(*engine.compile("let x = 40 + 2; x += 1;").unwrap_err().err_type(), ParseErrorType::UnknownOperator("+=".to_string()));

    assert!(matches!(engine.compile("let x = += 0;").unwrap_err().err_type(), ParseErrorType::Reserved(err) if err == "+="));
}

#[cfg(not(feature = "no_custom_syntax"))]
#[test]
fn test_tokens_custom_operator_identifiers() {
    let mut engine = Engine::new();

    // Register a custom operator called `foo` and give it
    // a precedence of 160 (i.e. between +|- and *|/).
    engine.register_custom_operator("foo", 160).unwrap();

    // Register a binary function named `foo`
    engine.register_fn("foo", |x: INT, y: INT| (x * y) - (x + y));

    assert_eq!(engine.eval_expression::<INT>("1 + 2 * 3 foo 4 - 5 / 6").unwrap(), 15);

    #[cfg(not(feature = "no_function"))]
    assert_eq!(
        engine
            .eval::<INT>(
                "
                    fn foo(x, y) { y - x }
                    1 + 2 * 3 foo 4 - 5 / 6
                "
            )
            .unwrap(),
        -1
    );
}

#[cfg(not(feature = "no_custom_syntax"))]
#[test]
fn test_tokens_custom_operator_symbol() {
    let mut engine = Engine::new();

    // Register a custom operator `#` and give it
    // a precedence of 160 (i.e. between +|- and *|/).
    engine.register_custom_operator("#", 160).unwrap();

    // Register a binary function named `#`
    engine.register_fn("#", |x: INT, y: INT| (x * y) - (x + y));

    assert_eq!(engine.eval_expression::<INT>("1 + 2 * 3 # 4 - 5 / 6").unwrap(), 15);

    // Register a custom operator named `=>`
    let _ = engine.register_custom_operator("=>", 160).unwrap_err();
    engine.disable_symbol("=>");
    engine.register_custom_operator("=>", 160).unwrap();
    engine.register_fn("=>", |x: INT, y: INT| (x * y) - (x + y));
    assert_eq!(engine.eval_expression::<INT>("1 + 2 * 3 => 4 - 5 / 6").unwrap(), 15);
}

#[test]
fn test_tokens_unicode_xid_ident() {
    let engine = Engine::new();
    let result = engine.eval::<INT>(
        "
            fn すべての答え() { 42 }
            すべての答え()
        ",
    );
    #[cfg(feature = "unicode-xid-ident")]
    assert_eq!(result.unwrap(), 42);

    #[cfg(not(feature = "unicode-xid-ident"))]
    let _ = result.unwrap_err();

    let result = engine.eval::<INT>(
        "
            fn _1() { 1 }
            _1()
        ",
    );
    let _ = result.unwrap_err();
}

/// Regression: `Engine::compact_script` must not fuse an operator with a
/// following character into a different token. In particular `x < -1` must not
/// compact to `x<-1`, which the lexer rejects as the invalid operator `<-`
/// ("This is not Go!"). The compacted output must always compile back.
///
/// Uses only core integer expressions so it holds under every feature set
/// (e.g. `no_function`, `no_float`, `only_i32`).
#[test]
fn test_compact_script_operator_adjacency() {
    let engine = Engine::new();

    for source in [
        "let a = 1 < -1;",  // `< -` would fuse into the invalid `<-`
        "let b = 5 - -2;",  // `- -` would fuse into the reserved `--`
        "let c = 2 * -1;",  // must stay valid
        "let d = 10 % -4;", // must stay valid
        "let e = 3 <= -2;", // `<=` must not be broken by the fix
    ] {
        // Sanity: the source itself compiles.
        engine.compile(source).unwrap();

        let compacted = engine.compact_script(source).unwrap();

        // No operator must have fused with the following `-`.
        assert!(!compacted.contains("<-") && !compacted.contains("--"), "compacted form fused an operator with `-`: {:?}", compacted);

        // The compacted form must compile back to the same program.
        engine.compile(&compacted).unwrap_or_else(|e| panic!("compacted {:?} failed to recompile: {}", compacted, e));
    }
}

/// `Engine::compact_script` must carry the whole text of a raw string, the `$` of an escaped `\${`
/// in a back-tick string, and the line break right after a back-tick. All were dropped, so the
/// compacted form meant something else or did not compile.
#[test]
fn test_compact_script_keeps_string_text() {
    let engine = Engine::new();

    for (source, expected) in [
        (r##"let a = #"x "y" \n z"#; a"##, r#"x "y" \n z"#),
        (r###"let a = ##"x "# y"##; a"###, r##"x "# y"##),
        (r##"let a = #""#; a"##, ""),
        (r##"let a = #"""#; a"##, r#"""#),
        ("let a = #\"one\n  two\"#; a", "one\n  two"),
        (r"let a = `x \${1} y`; a", "x ${1} y"),
        ("let a = `x ${1 + 1} y`; a", "x 2 y"),
        // The first line break after the back-tick is not part of the text, the second is.
        ("let a = `\n\nx`; a", "\nx"),
        ("let a = `\nx ${\n1 + 1}\n\ny`; a", "x 2\n\ny"),
    ] {
        assert_eq!(engine.eval::<String>(source).unwrap(), expected, "source {:?}", source);

        let compacted = engine.compact_script(source).unwrap();
        assert_eq!(engine.eval::<String>(&compacted).unwrap(), expected, "compacted {:?}", compacted);

        let compacted = engine.compact_script_keep_lines(source).unwrap();
        assert_eq!(engine.eval::<String>(&compacted).unwrap(), expected, "compacted {:?}", compacted);
    }
}

/// `Engine::compact_script_keep_lines` leaves every token on the line it has in the source.
#[cfg(not(feature = "no_position"))]
#[test]
fn test_compact_script_keep_lines() {
    let engine = Engine::new();

    let source = "
        // a comment
        let a = 1;   /* a block
        comment */ let b = -2;

        let c = `first
            second ${ a +

                b } third
            fourth`;
        let d = \"joined \\
                 up\"; let e = 1 <
            -1;
        //
        if a == 1 {
            a += 1;
        }
        missing";

    let compacted = engine.compact_script_keep_lines(source).unwrap();

    assert!(compacted.len() < source.len());
    assert!(!compacted.contains("//") && !compacted.contains("/*"), "{:?}", compacted);

    // The same text at the same lines.
    let lines: Vec<_> = compacted.split('\n').collect();
    assert_eq!(lines.len(), source.split('\n').count(), "{:?}", compacted);
    for (text, line) in [("let a=1;", 3), ("let b=-2;", 4), ("let c=", 6), ("let d=", 11), ("-1;", 13), ("a+=1;", 16), ("missing", 18)] {
        assert!(lines[line - 1].contains(text), "line {} has no {:?}: {:?}", line, text, compacted);
    }

    // Doing it twice changes nothing.
    assert_eq!(engine.compact_script_keep_lines(&compacted).unwrap(), compacted);

    // An error names the line of the source.
    for script in [source, &compacted] {
        assert_eq!(engine.run(script).unwrap_err().position().line(), Some(18), "{:?}", script);
    }

    // Plain compacting is not affected.
    assert_eq!(engine.compact_script("let a = 1;\n\nlet b = 2;").unwrap(), "let a=1;let b=2;");
}

/// `Engine::compact_script` must remove doc-comments too. They were kept without their line break,
/// so a `///` comment took all the code after it.
#[cfg(not(feature = "no_function"))]
#[test]
fn test_compact_script_removes_doc_comments() {
    let engine = Engine::new();

    let source = "
        /// Adds one.
        fn foo(x) { x + 1 }

        /** Adds
            two. */
        fn bar(x) { x + 2 }
        foo(40) + bar(-1)";

    assert_eq!(engine.eval::<INT>(source).unwrap(), 42);
    for compacted in [engine.compact_script(source).unwrap(), engine.compact_script_keep_lines(source).unwrap()] {
        assert!(!compacted.contains("Adds"), "{:?}", compacted);
        assert_eq!(engine.eval::<INT>(&compacted).unwrap(), 42, "{:?}", compacted);
    }
}
