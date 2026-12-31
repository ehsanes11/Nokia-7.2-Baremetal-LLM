# Nokia 7.2 Bare-Metal LLM — Engineering Rules

- Verify every claim against actual repository files, git state, and live device dumps before relying on it.
- Clearly distinguish verified hardware facts from hypotheses.
- Do NOT assume physical SoC identity (SDM636 vs. SDM660 evidence conflicts).
- Do NOT fabricate hardware addresses, register offsets, IRQ numbers, or boot parameters.
- Before writing code, run `git status` and inspect existing crates, docs, and validation scripts so completed work is not repeated.
- Never flash, root, or modify device partitions unless explicitly instructed.
