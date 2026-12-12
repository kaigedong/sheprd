#!/usr/bin/env python3
"""Reject Kotlin regular expressions that Android's ICU engine cannot compile.

JVM unit tests compile patterns with java.util.regex, which treats a stray
`{` or `}` as a literal. On a phone, Android compiles them with ICU, which
throws PatternSyntaxException instead. A pattern in a companion object or
top-level val then fails class initialization and crashes the app on launch.

This scans every Regex(...), Pattern.compile(...), and "...".toRegex() call
with a literal pattern in android/**/src/main and fails on a brace ICU rejects.
Patterns built with string templates are skipped.

Usage: check_icu_regex.py            check the Android sources
       check_icu_regex.py --self-test run this checker's own tests

Uses only Python's standard library.
"""
from __future__ import annotations

import os
from pathlib import Path
import re
import sys
import unittest

ANDROID = Path(__file__).resolve().parents[1]

_LITERAL = r'("""[\s\S]*?"""|"(?:[^"\\\n]|\\.)*")'
_CALLS = [
    re.compile(r"\bRegex\(\s*" + _LITERAL),
    re.compile(r"\bPattern\.compile\(\s*" + _LITERAL),
    re.compile(_LITERAL + r"\s*\.toRegex\("),
]
_ESCAPES = {"n": "\n", "t": "\t", "r": "\r", "b": "\b", "\\": "\\", '"': '"', "'": "'", "$": "$"}
_QUANTIFIER = re.compile(r"\{\d+(,\d*)?\}")
_BRACED_ESCAPES = set("pPxN")


def kotlin_string(literal: str) -> str | None:
    """The value of a Kotlin string literal, or None if it uses templates."""
    if literal.startswith('"""'):
        body = literal[3:-3]
        return None if re.search(r"\$[A-Za-z_{]", body) else body
    body, out, i = literal[1:-1], [], 0
    while i < len(body):
        c = body[i]
        if c == "$" and i + 1 < len(body) and (body[i + 1].isalpha() or body[i + 1] in "_{"):
            return None
        if c == "\\":
            nxt = body[i + 1]
            if nxt == "u":
                out.append(chr(int(body[i + 2 : i + 6], 16)))
                i += 6
                continue
            out.append(_ESCAPES.get(nxt, nxt))
            i += 2
            continue
        out.append(c)
        i += 1
    return "".join(out)


def icu_brace_error(pattern: str) -> int | None:
    """Index of the first brace ICU rejects outside a character class, or None."""
    i, depth = 0, 0
    while i < len(pattern):
        c = pattern[i]
        if c == "\\":
            if i + 1 < len(pattern) and pattern[i + 1] in _BRACED_ESCAPES and pattern[i + 2 : i + 3] == "{":
                end = pattern.find("}", i + 3)
                if end < 0:
                    return i
                i = end + 1
                continue
            i += 2
            continue
        if depth:
            if c == "[":
                depth += 1
            elif c == "]":
                depth -= 1
            i += 1
            continue
        if c == "[":
            depth, i = 1, i + 1
            if pattern[i : i + 1] == "^":
                i += 1
            if pattern[i : i + 1] == "]":
                i += 1
            continue
        if c == "{":
            match = _QUANTIFIER.match(pattern, i)
            if not match or i == 0:
                return i
            i = match.end()
            continue
        if c == "}":
            return i
        i += 1
    return None


def without_comments(text: str) -> str:
    """Kotlin source with comments blanked out, keeping offsets and line breaks.

    String literals are kept as they are, so a `//` inside one stays code.
    Kotlin block comments nest.
    """
    out, i, n = list(text), 0, len(text)

    def blank(start: int, end: int) -> None:
        for k in range(start, end):
            if out[k] != "\n":
                out[k] = " "

    while i < n:
        if text.startswith('"""', i):
            end = text.find('"""', i + 3)
            i = n if end < 0 else end + 3
            while i < n and text[i] == '"':
                i += 1
        elif text[i] == '"':
            i += 1
            while i < n and text[i] not in '"\n':
                i += 2 if text[i] == "\\" else 1
            i += 1
        elif text[i] == "'":
            end = text.find("'", i + 2 if text[i + 1 : i + 2] == "\\" else i + 1)
            i = n if end < 0 else end + 1
        elif text.startswith("//", i):
            end = text.find("\n", i)
            end = n if end < 0 else end
            blank(i, end)
            i = end
        elif text.startswith("/*", i):
            start, depth, i = i, 1, i + 2
            while i < n and depth:
                if text.startswith("/*", i):
                    depth, i = depth + 1, i + 2
                elif text.startswith("*/", i):
                    depth, i = depth - 1, i + 2
                else:
                    i += 1
            blank(start, i)
        else:
            i += 1
    return "".join(out)


def findings(root: Path = ANDROID) -> list[str]:
    out = []
    for path in sorted(root.glob("**/src/main/**/*.kt")):
        if "build" in path.relative_to(root).parts:
            continue
        text = without_comments(path.read_text(encoding="utf-8"))
        for call in _CALLS:
            for match in call.finditer(text):
                pattern = kotlin_string(match.group(1))
                if pattern is None:
                    continue
                index = icu_brace_error(pattern)
                if index is not None:
                    line = text.count("\n", 0, match.start()) + 1
                    rel = path.relative_to(root.parent)
                    out.append(
                        f"{rel}:{line}: Android ICU rejects the unescaped brace at index {index} "
                        f"of {pattern!r}; escape it as \\{pattern[index]}"
                    )
    return out


class CheckerTests(unittest.TestCase):
    def test_the_pattern_that_crashed_the_play_build_is_rejected(self):
        crashed = r"::button\[[^\[\]\n]*]\([^()\s]*\)(\{expires=[^}\s]*})?"
        brace = crashed.rindex("}")
        self.assertEqual(icu_brace_error(crashed), brace)
        self.assertIsNone(icu_brace_error(crashed[:brace] + "\\}" + crashed[brace + 1 :]))

    def test_quantifiers_and_braced_escapes_are_accepted(self):
        for ok in [r"[0-9a-f]{8}(-[0-9a-f]{4}){3}", r"a{2,}", r"a{1,38}", r"\p{M}+", r"\P{L}", r"\x{1F600}", r"\{(n)\}", r"[{}]", r"[]{}]", r"[^]}]"]:
            with self.subTest(pattern=ok):
                self.assertIsNone(icu_brace_error(ok))

    def test_stray_braces_are_rejected(self):
        for bad, index in [("a}", 1), ("{x}", 0), ("a{x}", 1), ("a{,2}", 1), ("{2}", 0), ("[a]}", 3)]:
            with self.subTest(pattern=bad):
                self.assertEqual(icu_brace_error(bad), index)

    def test_kotlin_strings_are_decoded_and_templates_skipped(self):
        self.assertEqual(kotlin_string(r'"\\{(a)\\}"'), r"\{(a)\}")
        self.assertEqual(kotlin_string('"""a}"""'), "a}")
        self.assertEqual(kotlin_string(r'"A\$"'), "A$")
        self.assertIsNone(kotlin_string(r'"\\b$wrong\\b"'))
        self.assertIsNone(kotlin_string('"""${x}"""'))

    def test_comments_are_skipped_but_strings_kept(self):
        source = 'a // Regex("}")\n/* x /* Regex("}") */ y */ "// }" \'"\' """/*""" b'
        cleaned = without_comments(source)
        self.assertEqual(len(cleaned), len(source))
        self.assertEqual(cleaned.count("\n"), 1)
        self.assertNotIn("Regex", cleaned)
        self.assertIn('"// }"', cleaned)
        self.assertIn('"""/*""" b', cleaned)

    def test_calls_are_found_in_sources(self):
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            src = Path(tmp) / "android/m/src/main/kotlin/A.kt"
            src.parent.mkdir(parents=True)
            src.write_text(
                'val a = Regex("""x}""")\n'
                'val b = Pattern.compile("y{1}")\n'
                'val c = "z}".toRegex()\n'
                'val d = Regex("\\\\s+", RegexOption.IGNORE_CASE)\n'
                '// val e = Regex("}")\n'
                '/** Regex("}") is an example. */\n'
                'val f = Regex("x") // and "}".toRegex()\n'
            )
            found = findings(Path(tmp) / "android")
        self.assertEqual(len(found), 2, found)
        self.assertIn("A.kt:1:", found[0])
        self.assertIn("A.kt:3:", found[1])


def main() -> int:
    if "--self-test" in sys.argv[1:]:
        return 0 if unittest.main(argv=[sys.argv[0]], exit=False).result.wasSuccessful() else 1
    problems = findings()
    for problem in problems:
        print(f"::error::{problem}" if "GITHUB_ACTIONS" in os.environ else problem)
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
