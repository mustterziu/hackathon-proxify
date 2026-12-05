// Records the demo video by driving a running Bridge server in a browser.
// Follows docs/demo-script.md. Each line in lines.cjs is shown as a caption,
// and, with narration, spoken: the browser waits for a line to finish before
// the next one starts, and the start times go to timeline.json for mixing.
//
//   node scripts/demo/record.cjs BASE_URL OUT_DIR
//
// Use scripts/demo/record.sh, which starts a fresh server for you. The run
// adapts to the server: with no API key it uses the _off lines and skips the
// AI-only comparison, so the video never claims answers a model didn't give.

const { chromium } = require('playwright');
const fs = require('fs');
const path = require('path');
const LINES = require('./lines.cjs');

const BASE = process.argv[2] || 'http://127.0.0.1:3000';
const OUT = process.argv[3] || 'demo-video';
const SIZE = { width: 1280, height: 720 };
// For editing in video/ with Remotion: DEMO_SCALE=1.5 records the same
// 1280x720 layout at 1920x1080 pixels (CSS zoom), and DEMO_CAPTIONS=off keeps
// the captions out of the picture (timeline.json still has them).
const SCALE = Number(process.env.DEMO_SCALE || 1);
const CAPTIONS = process.env.DEMO_CAPTIONS !== 'off';
const VOICE_DIR = process.env.DEMO_VOICE_DIR || '';
const DURATIONS = VOICE_DIR ? JSON.parse(fs.readFileSync(path.join(VOICE_DIR, 'durations.json'), 'utf8')) : {};
// Multiplies every pause. With a voice, the speech sets most of the pace.
const PACE = Number(process.env.DEMO_PACE || (VOICE_DIR ? 0.6 : 1.4));
// Silence between two spoken lines, in ms.
const BREATH = 350;
const BIO = "I'm Ana. Eight years of Java and Spring Boot, mostly REST services on PostgreSQL. Some Docker and Kotlin. I want to move to backend work in Go.";

// Answers for the graded check, picked by what each question asks. The model
// writes the questions, so the recorder can't know them in advance.
const ANSWERS = [
  // Most specific first: the first pattern that matches the question wins.
  [/initiali|zero value|declared|undefined|default value/, 'Every declared variable starts at its zero value: 0, "", false or nil, so it is never undefined. A local variable that is declared and never used is a compile error. In Java a local must be assigned before it is read, or the compiler refuses.'],
  [/:=|short (variable )?declaration|\bvar\b/, 'x := 5 declares x and infers its type, but only inside a function. var x int = 5 is the long form, and the one that works at package level.'],
  [/concurren|goroutine|channel|parallel|thread|simultaneous/, 'Goroutines are cheap, so a server can run thousands at once, and channels pass data between them safely. In Java the same job takes thread pools or virtual threads and more setup.'],
  [/error|exception|panic/, 'Go returns errors as ordinary values, and the caller checks them right away with if err != nil. Java throws exceptions and catches them with try and catch, often far from where they happened.'],
  [/defer|clean ?up|close/, 'defer runs a call when the surrounding function returns, so defer f.Close() right after opening a file keeps the cleanup next to the open, like try-with-resources in Java.'],
  [/pointer|address|by reference|by value/, 'Go passes values by copy. &x takes the address of x and *p reads or writes through the pointer, so a function that takes a pointer can change the caller\'s value. There is no pointer arithmetic.'],
  [/loop|for loop|iterat|range|while/, 'Go has only for: for i := 0; i < n; i++ {}, for cond {} as a while loop, and for i, v := range items {} over slices and maps.'],
  [/slice|array|append|list/, 'An array has a fixed length that is part of its type. A slice is a view over an array that grows with append, so it plays the role of ArrayList: s := []int{1, 2}; s = append(s, 3).'],
  [/\bmaps?\b|dictionar|key/, 'm := map[string]int{"a": 1} makes a map, like a HashMap. v, ok := m["b"] gives the zero value and ok false when the key is missing.'],
  [/interface/, 'Interfaces are satisfied implicitly: any type with the right methods implements the interface, with no implements keyword.'],
  [/struct|class|object|inherit|method/, 'Go has structs with methods instead of classes, and builds behaviour by composition and interfaces rather than the class inheritance Java uses.'],
  [/go run|go build|compil|binary|deploy/, 'Go compiles ahead of time to one native binary with no VM, so deploying is copying a file and it starts in milliseconds. Java compiles to bytecode that needs a JVM at runtime, and the app usually ships as a JAR or a container with the JVM inside.'],
  [/module|package|import|dependenc/, 'Dependencies are Go modules: go.mod lists them and go.sum pins exact versions, much like a Maven pom.xml. Code is grouped in packages, and a name is exported when it starts with a capital letter.'],
  [/hello|print|parameter|argument|function|func\b|return/, 'func greet(name string) { fmt.Println(name) }, called as greet("Ana"). The type goes after the parameter name, and a function can return several values, like (string, error).'],
  [/scenario|instead of|over java|rather than|would you (choose|pick)/, 'A small service that has to start fast and hold many open connections, like a gateway or a webhook receiver: one binary, low memory, goroutines per request. I would stay with Java where the team already runs Spring and the service leans on JPA or mature libraries.'],
  [/what is|what (go|golang) is|designed|why|choose|use case|typical|strength|purpose/, 'Go is a compiled, statically typed language from Google. Teams choose it for simple syntax, fast builds, a single binary to deploy and built-in concurrency, which suits APIs, network services and CLIs.'],
];
const GENERAL = 'Go favours simple, explicit code: small interfaces, errors as values, goroutines for concurrency, and one standard format with gofmt.';
const answerFor = question => (ANSWERS.find(([re]) => re.test(question.toLowerCase())) || [null, GENERAL])[1];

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
    // The video captures CSS pixels, so a sharper take needs a bigger
    // viewport with the page zoomed back to the 1280 px layout.
    viewport: { width: SIZE.width * SCALE, height: SIZE.height * SCALE },
    recordVideo: { dir: OUT, size: { width: SIZE.width * SCALE, height: SIZE.height * SCALE } },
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
  }, CAPTION_CSS
    + (CAPTIONS ? '' : '\n#demo-caption { display: none !important; }')
    + (SCALE === 1 ? '' : `\nhtml { zoom: ${SCALE}; }`));

  const page = await context.newPage();
  // The video starts with the page; spoken lines are timed from here.
  const videoStart = Date.now();
  const timeline = [];
  let speakingUntil = 0;
  const wait = ms => page.waitForTimeout(ms * PACE);
  const quiet = async () => {
    const left = speakingUntil - Date.now();
    if (left > 0) await page.waitForTimeout(left);
  };
  const say = async (id, ms = 0) => {
    const html = LINES[id];
    if (!html) throw new Error(`no line called ${id}`);
    await quiet();
    await page.evaluate(h => {
      sessionStorage.setItem('demo-caption', h);
      const box = document.getElementById('demo-caption');
      if (box) box.innerHTML = h;
    }, html);
    if (DURATIONS[id]) {
      timeline.push({ id, at: Date.now() - videoStart });
      speakingUntil = Date.now() + DURATIONS[id] + BREATH;
    }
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
  const mark = label => console.log(`${((Date.now() - videoStart) / 1000).toFixed(1)}s  ${label}`);

  // 0:00 Home ---------------------------------------------------------------
  await page.goto(BASE + '/');
  const aiOn = (await page.locator('.ai-pill').innerText()).includes('AI on');
  const line = id => (aiOn || !LINES[`${id}_off`] ? id : `${id}_off`);
  mark(`home (AI ${aiOn ? 'on' : 'off'})`);
  await say('intro', 3500);
  if (!aiOn) await say('intro_off', 3000);
  await point('.how', 1500);

  // Skill profile -------------------------------------------------------------
  await say('profile');
  await click('text=Start from your own profile');
  mark('new learner');
  await page.locator('textarea[name=bio]').pressSequentially(BIO.slice(0, 60), { delay: 18 });
  await page.locator('textarea[name=bio]').fill(BIO);
  await click('button:has-text("Draft my profile")');
  await say(line('draft'), 600);
  await point('table.skills-input', 3500);
  await page.locator('input[name=goal_kind][value=role]').check();
  await page.locator('select[name=role_id]').selectOption({ label: 'Backend Engineer (Go)' });
  await say('goal', 1200);
  await quiet();
  await click('button:has-text("Build my path")');
  const learner = page.url().split('?')[0];
  mark('plan');

  // Gap analysis ----------------------------------------------------------------
  await scrollTo('h2:has-text("Gap analysis")', 400);
  await say('gaps', 3000);
  await say('gaps_edit', 300);
  const remove = page.locator('table.compact button[aria-label^="Remove "]').first();
  await click(remove, 900);
  await page.locator('summary:has-text("taken off by you")').click();
  await wait(700);
  await click('button:has-text("put back")', 800);
  await page.locator('input[aria-label="Skill to add"]').fill('Redis');
  await click('form[action$="/gaps/add"] button', 800);

  // Learning path -----------------------------------------------------------
  await scrollTo('.today', 300);
  await say('path', 3000);
  await point('.path li.next', 800);
  await say('transfer', 3200);
  await point('.faster', 2400);
  mark('step');

  // Agent feature: the step note, and the comparison -----------------------
  await quiet();
  await click('a:has-text("Start today’s session")');
  // The comparison link only appears when the model wrote the note. If it
  // fell back, go on: the check at the end reports it and writes no MP4.
  if (aiOn && await page.locator('a:has-text("Compare with the built-in answer")').count()) {
    await say('note', 2500);
    await quiet();
    await click('a:has-text("Compare with the built-in answer")');
    await say('compare', 4500);
    await scrollTo('.compare-grid', 2500);
    await quiet();
    await click('a:has-text("Close comparison")');
  } else {
    await say('note_off', 3000);
  }
  mark('progress check');

  // Progress check ------------------------------------------------------------
  const graded = aiOn;
  if (graded) await say('quiz', 300);
  await click('button:has-text("Check what I know")');
  const boxes = page.locator('textarea[name=answer]');
  if (await boxes.count()) {
    const questions = await page.locator('.q').allInnerTexts();
    for (let i = 0; i < await boxes.count(); i++) {
      await boxes.nth(i).fill(answerFor(questions[i] || ''));
    }
    await wait(1200);
    await quiet();
    await click('button:has-text("Grade my answers")');
    const passed = await page.locator('.card.pass h2').count();
    questions.forEach((q, i) => console.log(`  Q${i + 1} ${q.slice(0, 110)}`));
    console.log(`  check: ${passed ? 'passed' : 'not yet'}: ${(await page.locator('.card.pass h2, .card.fail h2').first().innerText().catch(() => '?')).trim()}`);
    await say(passed ? 'graded' : 'graded_fail', 3500);
    await point('.card.pass, .card.fail', 1500);
  } else {
    await say('check_off', 1500);
    for (const box of await page.locator('input[name=check]').all()) await box.check();
    await click('button:has-text("Done")');
    await wait(2500);
  }
  mark('move');

  // Extension: reorder, with hard rules and an argument -----------------------
  // Pick a step that can legally move earlier, and one that can't, by
  // reading the move forms before showing anything.
  await quiet();
  await page.goto(learner);
  const hrefs = await page.$$eval('ol.path a', as => as.map(a => a.getAttribute('href')));
  let movable = null, stuck = null;
  for (const href of hrefs.slice(3)) {
    const html = await (await page.request.get(BASE + href + '/move')).text();
    if (!movable && html.includes('optgroup label="Possible"')) movable = href;
    if (!stuck && html.includes('optgroup label="Not possible')) stuck = href;
    if (movable && stuck) break;
  }
  if (movable) {
    await page.goto(BASE + movable + '/move');
    await say('move', 800);
    await point('select[name=before]', 1200);
    await page.locator('textarea[name=reason]').pressSequentially('My team starts a Go service next week.', { delay: 20 });
    await click('button:has-text("Ask Bridge")');
    await wait(4000);
  }
  if (stuck) {
    await quiet();
    await page.goto(BASE + stuck + '/move');
    const blocked = page.locator('optgroup[label^="Not possible"] option');
    await page.locator('select[name=before]').selectOption(await blocked.first().getAttribute('value'));
    await wait(800);
    await click('button:has-text("Ask Bridge")');
    await say('blocked', 3000);
  }
  mark('goal change');

  // Progress check when the path changes ---------------------------------------
  await quiet();
  await page.goto(learner + '/profile');
  await say('goal_change', 600);
  await page.locator('input[name=goal_kind][value=text]').check();
  await page.locator('input[name=goal_text]').pressSequentially('Build a CLI tool in Rust', { delay: 25 });
  await click('button:has-text("Change goal")');
  await scrollTo('.change', 300);
  await say(line('change'), 4000);
  await say('skip', 300);
  await click('button:has-text("Skip a day")', 500);
  await click('button:has-text("Skip a day")', 500);
  await point('.today .pill', 1200);
  if (await page.locator('.today .note').count()) await point('.today .note', 1800);
  mark('failure');

  // Everything up to here should be the model's own work when AI is on. Read
  // the call journal now, before the chaos switch breaks the model on purpose.
  const { calls } = await (await page.request.get(BASE + '/api/agent')).json();

  // When the LLM fails -------------------------------------------------------------
  await quiet();
  await page.goto(BASE + '/agent');
  await say('fail', 600);
  await page.locator('input[name=mode][value=overloaded]').check();
  await click('.chaos button:has-text("Apply")');
  await quiet();
  await page.goto(learner);
  await click('a:has-text("Start today’s session")');
  await say('fallback', 2800);
  await quiet();
  await page.goto(BASE + '/agent');
  await say('policy', 4200);
  await page.locator('input[name=mode][value=off]').check();
  await click('.chaos button:has-text("Apply")', 400);
  await say('outro', 3000);
  await quiet();
  await page.waitForTimeout(800);
  mark('end');

  const video = page.video();
  await context.close();
  await browser.close();
  const raw = await video.path();
  const target = path.join(OUT, 'raw.webm');
  fs.renameSync(raw, target);
  console.log(`raw video: ${target}`);
  if (VOICE_DIR) {
    fs.writeFileSync(path.join(OUT, 'timeline.json'), JSON.stringify(timeline, null, 1));
    console.log(`timeline: ${timeline.length} spoken lines`);
  }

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
