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
import { CHAPTERS, Plan } from "./data";
import { COLORS, gradientText, Logo, MONO, Stage } from "./theme";

export const Outro: React.FC<{ plan: Plan }> = ({ plan }) => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const enter = (start: number) => ({
    opacity: interpolate(frame, [start, start + 0.6 * fps], [0, 1], {
      extrapolateLeft: "clamp",
      extrapolateRight: "clamp",
      easing: Easing.bezier(0.16, 1, 0.3, 1),
    }),
    translate: interpolate(frame, [start, start + 0.6 * fps], ["0px 24px", "0px 0px"], {
      extrapolateLeft: "clamp",
      extrapolateRight: "clamp",
      easing: Easing.bezier(0.16, 1, 0.3, 1),
    }),
  });

  return (
    <Stage>
      {plan.outro ? (
        <Sequence from={Math.round(0.5 * fps)} layout="none" name="Outro voice">
          <Audio src={staticFile(`demo/voice/${plan.outro.id}.mp3`)} />
        </Sequence>
      ) : null}
      <AbsoluteFill style={{ justifyContent: "center", alignItems: "center", gap: 56 }}>
        <Interactive.Div
          name="Brand"
          style={{ display: "flex", alignItems: "center", gap: 28, ...enter(0) }}
        >
          <Logo size={96} />
          <span style={{ fontSize: 120, fontWeight: 800, letterSpacing: "-0.03em" }}>Bridge</span>
        </Interactive.Div>
        <Interactive.Div
          name="Tagline"
          style={{ fontSize: 56, fontWeight: 650, letterSpacing: "-0.02em", ...enter(0.4 * fps) }}
        >
          Go beyond your stack, <span style={gradientText}>starting from where you are.</span>
        </Interactive.Div>
        <div
          style={{
            display: "grid",
            gridTemplateColumns: "repeat(3, auto)",
            gap: "18px 48px",
            marginTop: 8,
          }}
        >
          {CHAPTERS.map((name, i) => (
            <Interactive.Div
              key={name}
              name={name}
              style={{
                fontSize: 34,
                fontWeight: 600,
                color: COLORS.text,
                display: "flex",
                gap: 14,
                alignItems: "center",
                ...enter((1.4 + i * 0.18) * fps),
              }}
            >
              <span style={{ color: "#6fcf97", fontWeight: 800 }}>✓</span>
              {name}
            </Interactive.Div>
          ))}
        </div>
        <Interactive.Div
          name="Repository"
          style={{ fontFamily: MONO, fontSize: 32, color: COLORS.muted, ...enter(2.8 * fps) }}
        >
          github.com/mustterziu/hackathon-proxify
        </Interactive.Div>
      </AbsoluteFill>
    </Stage>
  );
};
