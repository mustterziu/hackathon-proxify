import { Audio, Video } from "@remotion/media";
import {
  Easing,
  Interactive,
  interpolate,
  Sequence,
  staticFile,
  useCurrentFrame,
  useVideoConfig,
} from "remotion";
import { Cursor } from "./Cursor";
import { chapterOf, CHAPTERS, Cue, Demo, Plan, toFrames } from "./data";
import { COLORS, Logo, MONO, Stage } from "./theme";

// The recording is 1920x1080 and shown at 80%, inside a browser frame.
const SCREEN = { width: 1536, height: 864 };
const CHROME = 46;
const LEFT = (1920 - SCREEN.width) / 2;
const TOP = 124;

export const Screen: React.FC<{ demo: Demo; plan: Plan }> = ({ demo, plan }) => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  // Where we are in the original recording.
  const ms = (frame / fps) * 1000 + plan.trimMs;
  // Cues are in time order.
  const index = plan.cues.filter((cue) => cue.at <= ms).length - 1;
  const current = index >= 0 ? plan.cues[index] : undefined;
  const next = plan.cues[index + 1];

  return (
    <Stage>
      {plan.cues.map((cue) => (
        <Sequence
          key={cue.id}
          from={toFrames(cue.at - plan.trimMs)}
          durationInFrames={toFrames(demo.durations[cue.id] + 400)}
          layout="none"
          name={`Voice: ${cue.id}`}
        >
          <Audio src={staticFile(`demo/voice/${cue.id}.mp3`)} />
        </Sequence>
      ))}
      <Chapters cues={plan.cues} ms={ms} current={current} />
      <Interactive.Div
        name="Browser window"
        style={{
          position: "absolute",
          left: LEFT,
          top: TOP,
          width: SCREEN.width,
          borderRadius: 18,
          overflow: "hidden",
          boxShadow: "0 30px 80px rgba(0, 0, 0, 0.55), 0 0 0 1px rgba(255, 255, 255, 0.08)",
          opacity: interpolate(frame, [0, 0.6 * fps], [0, 1], {
            extrapolateLeft: "clamp",
            extrapolateRight: "clamp",
          }),
          scale: interpolate(frame, [0, 0.8 * fps], [0.97, 1], {
            extrapolateLeft: "clamp",
            extrapolateRight: "clamp",
            easing: Easing.bezier(0.16, 1, 0.3, 1),
          }),
        }}
      >
        <BrowserBar />
        <div style={{ position: "relative", width: SCREEN.width, height: SCREEN.height }}>
          <Video
            src={staticFile("demo/screen.webm")}
            trimBefore={toFrames(plan.trimMs)}
            muted
            style={{ width: SCREEN.width, height: SCREEN.height, display: "block" }}
          />
          <Cursor points={demo.pointer ?? []} ms={ms} scale={SCREEN.width / 1920} />
        </div>
      </Interactive.Div>
      {current ? (
        <Caption
          key={current.id}
          html={demo.lines[current.id]}
          startMs={current.at}
          endMs={Math.min(next?.at ?? Infinity, current.at + demo.durations[current.id] + 1800)}
          ms={ms}
        />
      ) : null}
    </Stage>
  );
};

const BrowserBar: React.FC = () => (
  <div
    style={{
      height: CHROME,
      backgroundColor: "#e8ebf0",
      display: "flex",
      alignItems: "center",
      padding: "0 20px",
      gap: 9,
      position: "relative",
    }}
  >
    {["#ff5f57", "#febc2e", "#28c840"].map((color) => (
      <span key={color} style={{ width: 14, height: 14, borderRadius: 7, backgroundColor: color }} />
    ))}
    <span
      style={{
        position: "absolute",
        left: "50%",
        translate: "-50% 0",
        fontFamily: MONO,
        fontSize: 19,
        color: "#4a5466",
        backgroundColor: "#f7f8fa",
        padding: "5px 60px",
        borderRadius: 8,
      }}
    >
      localhost:3000
    </span>
  </div>
);

// The chapter bar: which of the capabilities is on screen, and which are done.
const Chapters: React.FC<{ cues: Cue[]; ms: number; current?: Cue }> = ({ cues, ms, current }) => {
  const active = current ? chapterOf(current.id) : -1;
  const reached = new Set(cues.filter((cue) => cue.at <= ms).map((cue) => chapterOf(cue.id)));
  // When the active chapter started, for a short highlight fade.
  const since = current
    ? Math.min(...cues.filter((cue) => cue.at <= ms && chapterOf(cue.id) === active).map((cue) => cue.at))
    : 0;
  const glow = interpolate(ms - since, [0, 350], [0, 1], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });

  return (
    <div
      style={{
        position: "absolute",
        left: LEFT,
        width: SCREEN.width,
        top: 40,
        height: 56,
        display: "flex",
        alignItems: "center",
        justifyContent: "space-between",
      }}
    >
      <div style={{ display: "flex", alignItems: "center", gap: 14 }}>
        <Logo size={34} />
        <span style={{ fontSize: 32, fontWeight: 750, letterSpacing: "-0.02em" }}>Bridge</span>
      </div>
      <div style={{ display: "flex", gap: 10 }}>
        {CHAPTERS.map((name, i) => {
          const isActive = i === active;
          const done = reached.has(i) && !isActive;
          return (
            <span
              key={name}
              style={{
                fontSize: 22,
                fontWeight: 650,
                padding: "10px 18px",
                borderRadius: 999,
                border: `1.5px solid ${isActive ? "transparent" : "rgba(169, 184, 255, 0.28)"}`,
                backgroundColor: isActive
                  ? `rgba(238, 241, 247, ${glow})`
                  : done
                    ? "rgba(49, 87, 213, 0.22)"
                    : "transparent",
                color: isActive ? COLORS.stage : done ? COLORS.text : COLORS.muted,
              }}
            >
              {done ? "✓ " : ""}
              {name}
            </span>
          );
        })}
      </div>
    </div>
  );
};

const Caption: React.FC<{ html: string; startMs: number; endMs: number; ms: number }> = ({
  html,
  startMs,
  endMs,
  ms,
}) => (
  <div
    style={{
      position: "absolute",
      left: 0,
      right: 0,
      bottom: 92,
      display: "flex",
      justifyContent: "center",
      opacity: interpolate(ms, [startMs, startMs + 250, endMs - 300, endMs], [0, 1, 1, 0], {
        extrapolateLeft: "clamp",
        extrapolateRight: "clamp",
      }),
      translate: interpolate(ms, [startMs, startMs + 350], ["0px 16px", "0px 0px"], {
        extrapolateLeft: "clamp",
        extrapolateRight: "clamp",
        easing: Easing.bezier(0.16, 1, 0.3, 1),
      }),
    }}
  >
    <style>{`.caption b { color: ${COLORS.violet}; font-weight: 750; }`}</style>
    <div
      className="caption"
      style={{
        maxWidth: 1380,
        padding: "18px 32px",
        borderRadius: 18,
        backgroundColor: "rgba(11, 15, 26, 0.96)",
        boxShadow: "0 12px 40px rgba(0, 0, 0, 0.35)",
        fontSize: 35,
        fontWeight: 600,
        lineHeight: 1.35,
        textAlign: "center",
        color: "#fff",
      }}
      // Our own caption text from scripts/demo/lines.cjs; <b> marks key words.
      dangerouslySetInnerHTML={{ __html: html }}
    />
  </div>
);
