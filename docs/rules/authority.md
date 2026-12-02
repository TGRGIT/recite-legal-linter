# Authority

One rule. It does not ask whether a citation is written correctly. It asks whether the
cited decision binds the court you are filing in.

Read [the index](README.md) first. It gives the glossary, the four manuals, and the five
steps that validate any rule.

---

## `authority-persuasive`

**Severity: warning.** Topic: authority — precedential weight.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | — |
| Bluebook (21st ed.) | — |
| Indigo Book (2d ed.) | — |
| McGill Guide (9th ed.) | — |

Every row is an em dash because **no manual states this rule**. It comes from the judicial
hierarchy, not from a citation manual. `--list-rules` prints "judicial hierarchy" where a
rule number would go.

**What it reports.** You named the court you are filing in, and one of your authorities does
not bind it. The finding names the cited court, names your forum, and says why the one does
not bind the other.

The rule says nothing until you name your forum:

```toml
[authority]
court = "9th Cir."
```

Citing persuasive authority is proper. The rule exists so that you know which of your
authorities are which.

**Why the rule is correct.** The hierarchy recite applies is the ordinary American law of
vertical precedent. The README sets it out in full under "Mandatory or persuasive
authority". In short:

* The Supreme Court of the United States is bound only by its own decisions.
* A federal court of appeals follows the Supreme Court and its own prior panels.
* A federal district or bankruptcy court follows the Supreme Court and its own circuit. It
  binds nothing, not even itself.
* A state court of last resort follows the Supreme Court on federal questions, and itself.
* A federal court of appeals does not bind a state court, even a state court inside that
  circuit.

**Three answers, and only one of them produces a finding.** recite grades each authority as
mandatory, persuasive or conditional, and reports only the persuasive ones. **Conditional**
is the answer where the relationship depends on the question, and a linter cannot read a
proposition to tell which question it is. A state court of last resort in a federal forum is
conditional: it is final on that state's law and binds nothing on a federal question. The
Supreme Court in a state forum is conditional for the mirror reason. No finding is produced
in either case, so silence from this rule does not mean "mandatory".

**Limits you must know.**

* recite reads the court from the parenthetical. It cannot tell a published decision from an
  unpublished one, so a same-circuit citation to the Federal Appendix is graded mandatory
  although a non-precedential disposition does not bind.
* recite does not model the Canadian hierarchy, so the rule is absent under
  `--schema mcgill`. That is a limit in recite. Canada has vertical precedent, and
  `courts_ca.toml` already records the court levels.

**How to validate it.**

1. Read the "Mandatory or persuasive authority" section of the README, and the table of
   forums and what binds them.
2. Write a configuration file naming a forum, and lint a citation from a different circuit.
   recite reports it and gives the reason.

```bash
printf '[authority]\ncourt = "9th Cir."\n' > /tmp/forum.toml
printf 'Doe v. Roe, 400 F.3d 100 (7th Cir. 2005).\n' | recite --stdin -c /tmp/forum.toml
```

3. Lint a Supreme Court citation against the same forum. recite reports nothing, because the
   Supreme Court binds the Ninth Circuit.

```bash
printf 'Roe v. Wade, 410 U.S. 113 (1973).\n' | recite --stdin -c /tmp/forum.toml
```

4. Lint the first citation with no `[authority]` section. recite reports nothing, because
   the rule is silent without a forum.
5. Read the reason on each finding. The reason is the claim the rule makes, and it is the
   part to check against the law.

The rule code is in [`crates/recite-core/src/authority.rs`](../../crates/recite-core/src/authority.rs)
and [`crates/recite-core/src/rules/authority.rs`](../../crates/recite-core/src/rules/authority.rs).
