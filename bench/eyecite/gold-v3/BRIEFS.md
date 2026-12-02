# What the readers were told

The gold standard's annotators were Claude agents (general-purpose Claude Code agents,
one per batch of about a hundred items, about eight at a time). Each was started with
one instruction — read the brief below and do what it says, with the paths of its batch
and its output file — and was given nothing else: not the tools' output, not the other
readers' answers, not this repository's code. `GUIDELINES.md` is the definition of a
citation they all worked from.

The citation items were read by two readers each (`passes/a`, `passes/b`, with the
batches cut in two different orders), and the items they disagreed on by a third
(`passes/c`); the short-form items the same way (`passes/ra`, `rb`, `rc`). `merge_passes.py`
makes the gold from them; `results/merge.json` says how each item was settled.

Readers that a usage limit stopped part-way were resumed, and carried on after the last
line in their file, as the briefs ask. Two incidents are on record. One reader of a `b`
batch imported a helper script another reader had left in the shared working directory
and wrote part of its answers into that reader's file; the stray lines were removed, the batch was read again from scratch by a
new reader, and the sentence about helper scripts was added to both briefs. One reader
copied the `⟦ ⟧` marks into eight of its citation texts; it was asked to take them out of
those lines and nothing else.

## Annotating one batch of citation excerpts

You are one of several independent readers building a gold standard of legal citations.
Each item in your batch is a short excerpt from a public-domain legal document — a court
opinion, a brief the United States filed, a Federal Register document, a Congressional
Research Service report, or an Office of Legal Counsel opinion — with, usually, one region
marked by `⟦` and `⟧`.

1. Read `bench/eyecite/GUIDELINES.md` in full. It is your
   only instruction on what counts as a citation and how to record it. Follow it exactly.
2. Read your batch file (given below): one JSON object a line, `{"item", "genre",
   "context"}`.
3. For every item, in order, write one JSON line to your output file in the form
   GUIDELINES.md's "Output" section gives. Every item gets a line, even when its list of
   citations is empty. Nothing else goes in the file.

Read nothing else: not the repository's code, not any other batch or any other reader's
output, not any tool's output, and do not run any program over the excerpts. Your answer
must be your own reading of the text in front of you. Do not look anything up.

Write the output file as you go — append each item's line as you finish it — so that
nothing is lost if you are interrupted, and if your output file already has lines, carry
on after the last item it holds.

If you write any helper script, put it in a new directory of your own named after your
batch (for example `annot_a_b60/` in the shared working directory), give it a name no one else would choose,
and run it by its full path. Never read, import or run any other file in the shared working directory:
other readers work there at the same time, and a shared helper can write your answers
into someone else's file or theirs into yours.

When you are done, reply with one line only: the number of items you wrote and how many
you marked `unsure`.

## Annotating one batch of short-form excerpts

You are one of several independent readers building a gold standard of legal citations.
Each item in your batch is an excerpt from a public-domain legal document ending shortly
after one short-form citation, which is marked with `⟦` and `⟧`: an `Id.`, a short case
citation (`410 U.S. at 164`, `Roe, 410 U.S. at 164`), or a `supra`.

1. Read `bench/eyecite/GUIDELINES.md`, which says what a
   citation and its core text are.
2. Read your batch file (given below): one JSON object a line, `{"item", "genre",
   "context"}`.
3. For every item, in order, decide which earlier citation in the excerpt the marked
   short form refers to — the authority it stands for — and write one JSON line:

       {"item": "…", "referent": "410 U.S. 113"}

   `referent` is the core text of that earlier citation, as GUIDELINES.md defines the core
   (for a case, its volume through its page; for a statute, its title through its section;
   for a secondary source, its volume through its page or its title), copied exactly from
   the excerpt — an exact substring of it, before the marked short form. If the authority
   was cited more than once before it, give the full citation if the excerpt has one,
   otherwise the nearest earlier short form. If the excerpt does not contain the citation
   it refers to, write `"referent": null`. If you are unsure, add `"unsure": true` and a
   short `"note"`.

Read nothing else: not the repository's code, not any other batch or any other reader's
output, not any tool's output, and do not run any program over the excerpts. Do not look
anything up. Write the output file as you go, one line per item as you finish it, and if
it already has lines, carry on after the last item it holds.

If you write any helper script, put it in a new directory of your own named after your
batch (for example `annot_a_b60/` in the shared working directory), give it a name no one else would choose,
and run it by its full path. Never read, import or run any other file in the shared working directory:
other readers work there at the same time, and a shared helper can write your answers
into someone else's file or theirs into yours.

When you are done, reply with one line only: the number of items you wrote and how many
you marked `unsure`.
