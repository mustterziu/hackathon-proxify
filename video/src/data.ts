import { staticFile } from "remotion";

// One spoken line: its id in scripts/demo/lines.cjs and when the recorder
// showed it, in ms from the start of the screen recording.
export type Cue = { id: string; at: number };

// A click or a field being typed into: when, and where in the recording's
// 1920x1080 pixels.
export type Pointer = { at: number; x: number; y: number; click: boolean };

// What video/prepare.sh writes to public/demo/demo.json.
export type Demo = {
  lines: Record<string, string>;
  durations: Record<string, number>;
  timeline: Cue[];
  pointer?: Pointer[];
  screenMs: number;
};

export const FPS = 30;
export const FADE = 18;

export const toFrames = (ms: number) => Math.round((ms / 1000) * FPS);

export const loadDemo = async (signal?: AbortSignal): Promise<Demo> => {
  const response = await fetch(staticFile("demo/demo.json"), { signal });
  if (!response.ok) {
    throw new Error("public/demo/demo.json is missing: run video/prepare.sh");
  }
  return response.json();
};

// How the take is cut: the intro line moves onto the title card, the outro
// line onto the closing card, and the recording runs from just before the
// first line it shows until the outro would have started.
export type Plan = {
  intro?: Cue;
  outro?: Cue;
  cues: Cue[];
  trimMs: number;
  titleFrames: number;
  screenFrames: number;
  outroFrames: number;
  totalFrames: number;
};

export const plan = (demo: Demo): Plan => {
  const intro = demo.timeline.find((cue) => cue.id.startsWith("intro"));
  const outro = demo.timeline.find((cue) => cue.id === "outro");
  const cues = demo.timeline.filter((cue) => cue !== intro && cue !== outro);
  const trimMs = Math.max(0, (cues[0]?.at ?? 0) - 900);
  const endMs = outro ? outro.at + 300 : demo.screenMs;
  const spoken = (cue?: Cue) => (cue ? demo.durations[cue.id] ?? 0 : 0);

  const titleFrames = toFrames(spoken(intro) + 900) + FADE;
  const screenFrames = toFrames(endMs - trimMs);
  const outroFrames = toFrames(spoken(outro) + 2800) + FADE;
  return {
    intro,
    outro,
    cues,
    trimMs,
    titleFrames,
    screenFrames,
    outroFrames,
    totalFrames: titleFrames + screenFrames + outroFrames - 2 * FADE,
  };
};

// The five capabilities the judges look for, plus the failure segment.
export const CHAPTERS = [
  "Skill profile",
  "Gap analysis",
  "Learning path",
  "Agent feature",
  "Progress check",
  "When the LLM fails",
];

const CHAPTER_OF: Record<string, number> = {
  profile: 0,
  draft: 0,
  draft_off: 0,
  goal: 0,
  gaps: 1,
  gaps_edit: 1,
  path: 2,
  transfer: 2,
  note: 3,
  note_off: 3,
  compare: 3,
  move: 3,
  blocked: 3,
  quiz: 4,
  graded: 4,
  graded_fail: 4,
  check_off: 4,
  goal_change: 4,
  change: 4,
  change_off: 4,
  skip: 4,
  fail: 5,
  fallback: 5,
  policy: 5,
};

export const chapterOf = (id: string) => CHAPTER_OF[id] ?? -1;
