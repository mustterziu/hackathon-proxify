// What the demo says, line by line. record.cjs shows each line as a caption;
// narrate.sh turns the same text into speech, so captions and voice match.
// <b> only marks words in the caption; the voice reads the plain text.
// Lines ending in _off are used when no API key is set.

module.exports = {
  intro: '<b>Bridge</b> starts from what a developer already knows and builds the shortest honest path to what they want next. It’s written in Rust.',
  intro_off: 'This recording runs <b>without an AI key</b>, so every answer comes from Bridge’s built-in fallbacks.',
  profile: '<b>Skill profile.</b> Paste a bio, and the agent drafts skills, levels and years, with the evidence for each.',
  draft: 'Drafted by the model; nothing is saved until it’s reviewed.',
  draft_off: 'Without a model, the draft comes from keyword matching. Nothing is saved until the learner reviews it.',
  goal: 'The goal: a <b>Backend Engineer</b> role in Go.',
  gaps: '<b>Gap analysis</b> starts from the skill graph: what the role needs, what Ana has, and why each gap exists.',
  gaps_edit: 'Gaps can be removed, put back, or added.',
  path: 'The <b>learning path</b>: one step per level, prerequisites first, each with a time estimate.',
  transfer: 'What Ana knows carries over: steps get shorter or <b>skippable</b>, and bigger daily budgets show an earlier finish.',
  note: '<b>The agent feature.</b> The note for this step is written for Ana’s background.',
  note_off: 'The <b>built-in</b> note: a general plan for the level, marked with where it came from.',
  compare: 'Here’s what the model changes: its advice for this learner on the left, and what everyone gets without a model on the right.',
  quiz: '<b>Progress check.</b> The model writes three questions for this step…',
  graded: '…and grades the answers with feedback. Two out of three finishes the step, with proof, and Bridge says what’s next.',
  graded_fail: '…and grades the answers, with feedback on each. Not yet: the step stays open, and Bridge says what it was looking for.',
  check_off: 'Without a model, the check is a self-check: tick what’s true, and the step is done on your word. Bridge says what comes next.',
  move: 'Move a step earlier, and the agent argues back with the real cost: the steps it pushes back, and by how many hours.',
  blocked: 'Some moves aren’t possible at all. That rule is code, not the model’s opinion.',
  goal_change: 'A new goal in plain words: a CLI tool in Rust, outside the starter graph.',
  change: '<b>When the path changes</b>, Bridge shows what was added, what was dropped and what still counts, with a note from the model.',
  change_off: '<b>When the path changes</b>, Bridge shows what was added, what was dropped, and which finished work still counts.',
  skip: 'Missing a day just moves the plan, with an optional catch-up.',
  fail: '<b>When the LLM fails:</b> this chaos switch breaks the model on purpose.',
  fallback: 'The step still gets a useful answer, marked <b>Built-in</b>. Never an error page.',
  policy: 'Each call gets a time budget, a retry, a repair round for bad JSON, and a circuit breaker. Then the built-in answer.',
  outro: '<b>Bridge.</b> Go beyond your stack, starting from where you are.',
};
