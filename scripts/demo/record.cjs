// Records the demo video by driving a running Bridge server in a browser.
// Follows docs/demo-script.md, with the spoken lines shown as captions.
//
//   node scripts/demo/record.cjs BASE_URL OUT_DIR
//
// Use scripts/demo/record.sh, which starts a fresh server for you. The run
// adapts to the server: with no API key it skips the AI-only segment and
// says so in the captions, so the video never claims answers a model didn't give.

const { chromium } = require('playwright');
const fs = require('fs');
const path = require('path');

const BASE = process.argv[2] || 'http://127.0.0.1:3000';
const OUT = process.argv[3] || 'demo-video';
const SIZE = { width: 1280, height: 720 };
// Multiplies every reading pause. Lower it if the video runs over 3:00.
const PACE = Number(process.env.DEMO_PACE || 1.4);
const BIO = "I'm Ana. Eight years of Java and Spring Boot, mostly REST services on PostgreSQL. Some Docker and Kotlin. I want to move to backend work in Go.";

const CAPTION_CSS = `
#demo-caption { position: fixed; left: 50%; bottom: 22px; transform: translateX(-50%);
  max-width: 1080px; width: max-content; padding: 10px 18px; border-radius: 12px;
  background: rgba(16, 20, 28, .88); color: #fff; font: 600 19px/1.4 system-ui, sans-serif;
  text-align: center; z-index: 99999; box-shadow: 0 6px 24px rgba(0,0,0,.25); pointer-events: none; }
#demo-caption:empty { display: none; }
#demo-caption b { color: #b9a2ff; }
.demo-point { outline: 3px solid #f5a524 !important; outline-offset: 3px; border-radius: 8px; }`;

(async () => {
  fs.mkdirSync(OUT, { recursive: true });
  const browser = await chromium.launch();
  const context = await browser.newContext({
    viewport: SIZE,
    recordVideo: { dir: OUT, size: SIZE },
    colorScheme: 'light',
  });
  // The caption lives in sessionStorage, so it survives page loads.
  await context.addInitScript(css => {
    const mount = () => {
      if (document.getElementById('demo-caption')) return;
      const style = document.createElement('style');
      style.textContent = css;
      document.head.appendChild(style);
      const box = document.createElement('div');
      box.id = 'demo-caption';
      box.innerHTML = sessionStorage.getItem('demo-caption') || '';
      document.body.appendChild(box);
    };
    if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', mount);
    else mount();
  }, CAPTION_CSS);

  const page = await context.newPage();
  const started = Date.now();
  const wait = ms => page.waitForTimeout(ms * PACE);
  const say = async (html, ms = 0) => {
    await page.evaluate(h => {
      sessionStorage.setItem('demo-caption', h);
      const box = document.getElementById('demo-caption');
      if (box) box.innerHTML = h;
    }, html);
    if (ms) await wait(ms);
  };
  const point = async (locator, ms = 900) => {
    const el = typeof locator === 'string' ? page.locator(locator).first() : locator;
    await el.scrollIntoViewIfNeeded();
    await el.evaluate(e => e.classList.add('demo-point'));
    await wait(ms);
    await el.evaluate(e => e.classList.remove('demo-point')).catch(() => {});
  };
  const click = async (locator, ms = 700) => {
    const el = typeof locator === 'string' ? page.locator(locator).first() : locator;
    await point(el, ms);
    await Promise.all([page.waitForLoadState('load'), el.click()]);
    await page.waitForLoadState('load');
  };
  const scrollTo = async (selector, ms = 600) => {
    await page.locator(selector).first().evaluate(e => e.scrollIntoView({ behavior: 'smooth', block: 'start' }));
    await wait(ms);
  };
  const mark = label => console.log(`${((Date.now() - started) / 1000).toFixed(1)}s  ${label}`);

  // 0:00 Home ---------------------------------------------------------------
  await page.goto(BASE + '/');
  const aiOn = (await page.locator('.ai-pill').innerText()).includes('AI on');
  mark(`home (AI ${aiOn ? 'on' : 'off'})`);
  await say('<b>Bridge</b> starts from what you already know and builds the shortest honest path to what you want next. Written in Rust.', 3500);
  if (!aiOn) await say('This recording runs <b>without an AI key</b>: every answer comes from Bridge’s built-in fallbacks.', 3000);
  await point('.how', 1500);

  // Skill profile -------------------------------------------------------------
  await click('text=Start from your own profile');
  mark('new learner');
  await say('<b>Skill profile.</b> Paste a bio and the agent drafts skills, levels, years and the evidence it used.', 1200);
  await page.locator('textarea[name=bio]').pressSequentially(BIO.slice(0, 60), { delay: 18 });
  await page.locator('textarea[name=bio]').fill(BIO);
  await click('button:has-text("Draft my profile")');
  await say(aiOn ? 'Drafted by the model: levels, years and the words each one came from. Nothing is saved until I review it.'
                 : 'Drafted by keyword matching, since no model is connected. Nothing is saved until I review it.', 600);
  await point('table.skills-input', 3500);
  await page.locator('input[name=goal_kind][value=role]').check();
  await page.locator('select[name=role_id]').selectOption({ label: 'Backend Engineer (Go)' });
  await say('Goal: the role <b>Backend Engineer (Go)</b>.', 1200);
  await click('button:has-text("Build my path")');
  const learner = page.url().split('?')[0];
  mark('plan');

  // Gap analysis ----------------------------------------------------------------
  await scrollTo('h2:has-text("Gap analysis")', 400);
  await say('<b>Gap analysis</b> starts from the skill graph: what the role needs, what Ana has, and why each gap is there.', 3000);
  await say('Skills can be removed…', 300);
  const remove = page.locator('table.compact button[aria-label^="Remove "]').first();
  const removed = (await remove.getAttribute('aria-label')).replace('Remove ', '');
  await click(remove, 900);
  await page.locator('summary:has-text("taken off by you")').click();
  await wait(700);
  await say(`…put back (${removed})…`, 300);
  await click('button:has-text("put back")', 800);
  await say('…or added: Redis.', 300);
  await page.locator('input[aria-label="Skill to add"]').fill('Redis');
  await click('form[action$="/gaps/add"] button', 800);

  // Learning path -----------------------------------------------------------
  await scrollTo('.today', 300);
  await say('<b>Learning path</b>: one step per level, prerequisites first, each with a time estimate and a finish date.', 3000);
  await point('.path li.next', 800);
  await say('What Ana knows carries over: steps get shorter (“thanks to Java”) or <b>skippable</b>.', 3200);
  await point('.faster', 0);
  await say('And bigger daily budgets, with the date each one reaches.', 2400);
  mark('step');

  // Agent feature: the step note, and the comparison -----------------------
  await click('a:has-text("Start today’s session")');
  // The comparison link only appears when the model wrote the note. If it
  // fell back, go on: the check at the end reports it and writes no MP4.
  if (aiOn && await page.locator('a:has-text("Compare with the built-in answer")').count()) {
    await say('<b>Agent feature.</b> The note for this step is written for Ana’s background.', 2500);
    await click('a:has-text("Compare with the built-in answer")');
    await say('Same step, side by side: the model’s advice on the left, what everyone gets without a model on the right.', 4500);
    await scrollTo('.compare-grid', 2500);
    await click('a:has-text("Close comparison")');
  } else {
    await say('<b>Built-in</b> note: a general plan for the level, marked with its source.', 3000);
  }
  mark('progress check');

  // Progress check ------------------------------------------------------------
  await say('<b>Progress check.</b> Three questions written for this step.', 300);
  await click('button:has-text("Check what I know")');
  const graded = await page.locator('textarea[name=answer]').count();
  if (graded) {
    const answers = [
      'Go returns errors as ordinary values, and the caller checks them right away with if err != nil, instead of throwing exceptions.',
      'Interfaces are satisfied implicitly: any type with the right methods implements the interface, with no implements keyword.',
      'go run compiles to a temporary binary and runs it; go build writes the binary to disk without running it.',
    ];
    const boxes = page.locator('textarea[name=answer]');
    for (let i = 0; i < graded; i++) await boxes.nth(i).fill(answers[i % answers.length]);
    await wait(1200);
    await click('button:has-text("Grade my answers")');
    const passed = await page.locator('.card.pass h2').count();
    await say(passed ? 'Graded by the model. Pass two of three and the step is done with the score as proof, and Bridge says what comes next.'
                     : 'Graded by the model: not yet. Bridge says what it was looking for, and the step stays open.', 3500);
    await point('.card.pass, .card.fail', 1500);
  } else {
    await say('Without a model it’s a self-check: tick what’s true, and the step is done on your word.', 1500);
    for (const box of await page.locator('input[name=check]').all()) await box.check();
    await click('button:has-text("Done")');
    await say('Done, and Bridge says what comes next.', 2500);
  }
  mark('move');

  // Extension: reorder, with hard rules and an argument -----------------------
  // Pick a step that can legally move earlier, and one that can't, by
  // reading the move forms before showing anything.
  await page.goto(learner);
  const hrefs = await page.$$eval('ol.path a', as => as.map(a => a.getAttribute('href')));
  let movable = null, stuck = null;
  for (const href of hrefs.slice(3)) {
    const html = await (await page.request.get(BASE + href + '/move')).text();
    if (!movable && html.includes('optgroup label="Possible"')) movable = href;
    if (!stuck && html.includes('optgroup label="Not possible')) stuck = href;
    if (movable && stuck) break;
  }
  await say('<b>Extension:</b> move a step earlier. The hard rules are code; the agent argues about the rest.', 800);
  if (movable) {
    await page.goto(BASE + movable + '/move');
    await point('select[name=before]', 1200);
    await page.locator('textarea[name=reason]').pressSequentially('My team starts a Go service next week.', { delay: 20 });
    await click('button:has-text("Ask Bridge")');
    await say('The verdict, with the real cost: what gets pushed back, and by how long.', 4000);
  }
  if (stuck) {
    await page.goto(BASE + stuck + '/move');
    const blocked = page.locator('optgroup[label^="Not possible"] option');
    await page.locator('select[name=before]').selectOption(await blocked.first().getAttribute('value'));
    await say('Before one of its prerequisites?', 1000);
    await click('button:has-text("Ask Bridge")');
    await say('Not possible, whatever the reason. The rule is code, not the model’s opinion.', 3000);
  }
  mark('goal change');

  // Progress check when the path changes ---------------------------------------
  await page.goto(learner + '/profile');
  await say('Everything about the learner lives in <b>Profile &amp; goal</b>. New goal, in my own words:', 1200);
  await page.locator('input[name=goal_kind][value=text]').check();
  await page.locator('input[name=goal_text]').pressSequentially('Build a CLI tool in Rust', { delay: 25 });
  await click('button:has-text("Change goal")');
  await scrollTo('.change', 300);
  await say('<b>When the path changes</b>: what was added, what was dropped, and finished work that still counts.', 4000);
  await say('<b>Extension:</b> miss a day and the plan moves, with an optional catch-up.', 300);
  await click('button:has-text("Skip a day")', 500);
  await click('button:has-text("Skip a day")', 500);
  await point('.today .pill', 1200);
  await point('.today .note', 1800);
  mark('failure');

  // Everything up to here should be the model's own work when AI is on. Read
  // the call journal now, before the chaos switch breaks the model on purpose.
  const { calls } = await (await page.request.get(BASE + '/api/agent')).json();

  // When the LLM fails -------------------------------------------------------------
  await page.goto(BASE + '/agent');
  await say('<b>When the LLM fails.</b> A chaos switch breaks the model on purpose: here, “overloaded”.', 1200);
  await page.locator('input[name=mode][value=overloaded]').check();
  await click('.chaos button:has-text("Apply")');
  await page.goto(learner);
  await click('a:has-text("Start today’s session")');
  await say('Still a useful answer, marked <b>Built-in</b>. Never an error page.', 2800);
  await page.goto(BASE + '/agent');
  await say('Each call: time budget, one retry, a repair round for bad JSON, a circuit breaker, then the fallback.', 4200);
  await page.locator('input[name=mode][value=off]').check();
  await click('.chaos button:has-text("Apply")', 400);
  await say('<b>Bridge.</b> Go beyond your stack, starting from where you are.', 3000);
  mark('end');

  const video = page.video();
  await context.close();
  await browser.close();
  const raw = await video.path();
  const target_ = path.join(OUT, 'raw.webm');
  fs.renameSync(raw, target_);
  console.log(`raw video: ${target_}`);

  // A captioned video can't show that a call quietly fell back, so check here:
  // with AI on, every answer before the chaos segment must be the model's.
  const fellBack = calls.filter(c => c.source.kind === 'fallback');
  console.log(`agent calls before the chaos segment: ${calls.length - fellBack.length} from the model, ${fellBack.length} built-in`);
  if (aiOn && fellBack.length) {
    for (const c of fellBack.reverse()) console.error(`  ${c.task} fell back: ${c.attempts.join(' / ')}`);
    console.error('AI is on but these answers are built-in, so the video would show them under AI captions.');
    console.error('Check the provider on /agent and record again. No MP4 was written.');
    process.exit(3);
  }
})().catch(e => { console.error(e); process.exit(1); });
