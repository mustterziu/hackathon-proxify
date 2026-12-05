import { Audio } from "@remotion/media";
import {
  AbsoluteFill,
  Easing,
  Interactive,
  interpolate,
  Sequence,
  staticFile,
  useCurrentFrame,
  useVideoConfig,
} from "remotion";
import { Plan } from "./data";
import { COLORS, gradientText, Logo, MONO, Stage } from "./theme";

const STACK = ["Rust", "axum", "askama", "SQLite", "GPT-4.1 or Claude"];

export const Title: React.FC<{ plan: Plan }> = ({ plan }) => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const enter = (start: number) => ({
    opacity: interpolate(frame, [start, start + 0.7 * fps], [0, 1], {
      extrapolateLeft: "clamp",
      extrapolateRight: "clamp",
      easing: Easing.bezier(0.16, 1, 0.3, 1),
    }),
    translate: interpolate(frame, [start, start + 0.7 * fps], ["0px 28px", "0px 0px"], {
      extrapolateLeft: "clamp",
      extrapolateRight: "clamp",
      easing: Easing.bezier(0.16, 1, 0.3, 1),
    }),
  });

  return (
    <Stage>
      {plan.intro ? (
        <Sequence from={Math.round(0.4 * fps)} layout="none" name="Intro voice">
          <Audio src={staticFile(`demo/voice/${plan.intro.id}.mp3`)} />
        </Sequence>
      ) : null}
      <AbsoluteFill
        style={{
          justifyContent: "center",
          paddingLeft: 180,
          paddingRight: 120,
          gap: 44,
        }}
      >
        <Interactive.Div
          name="Brand"
          style={{ display: "flex", alignItems: "center", gap: 22, ...enter(0) }}
        >
          <Logo size={64} />
          <span style={{ fontSize: 60, fontWeight: 750, letterSpacing: "-0.02em" }}>Bridge</span>
        </Interactive.Div>
        <Interactive.Div
          name="Headline"
          style={{
            fontSize: 92,
            fontWeight: 750,
            lineHeight: 1.08,
            letterSpacing: "-0.03em",
            ...enter(0.5 * fps),
          }}
        >
          Go beyond your stack,
          <br />
          starting from <span style={gradientText}>what you already know.</span>
        </Interactive.Div>
        <Interactive.Div
          name="Stack"
          style={{ display: "flex", gap: 16, flexWrap: "wrap", ...enter(6.4 * fps) }}
        >
          {STACK.map((item) => (
            <span
              key={item}
              style={{
                fontFamily: MONO,
                fontSize: 30,
                padding: "10px 22px",
                borderRadius: 999,
                border: `1.5px solid rgba(169, 184, 255, 0.35)`,
                backgroundColor: "rgba(49, 87, 213, 0.14)",
                color: COLORS.text,
              }}
            >
              {item}
            </span>
          ))}
        </Interactive.Div>
      </AbsoluteFill>
    </Stage>
  );
};
