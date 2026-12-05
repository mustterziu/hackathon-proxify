import { AbsoluteFill, interpolate, useCurrentFrame, useVideoConfig } from "remotion";

// The app's own palette (static/app.css), on a dark stage.
export const COLORS = {
  stage: "#0b0f1a",
  accent: "#3157d5",
  accent2: "#5b3fd6",
  light: "#a9b8ff",
  violet: "#b8a8ff",
  text: "#eef1f7",
  muted: "#9aa6b5",
};

export const FONT = "Inter, system-ui, sans-serif";
export const MONO = "'JetBrains Mono', ui-monospace, monospace";

// Dark backdrop with two slow brand-colored glows.
export const Stage: React.FC<{ children?: React.ReactNode }> = ({ children }) => {
  const frame = useCurrentFrame();
  const { durationInFrames } = useVideoConfig();
  const drift = interpolate(frame, [0, durationInFrames], [0, 6], {
    extrapolateRight: "clamp",
  });
  return (
    <AbsoluteFill
      style={{
        backgroundColor: COLORS.stage,
        backgroundImage: [
          `radial-gradient(ellipse 45% 55% at ${22 + drift}% 18%, rgba(49, 87, 213, 0.32), transparent 70%)`,
          `radial-gradient(ellipse 40% 50% at ${80 - drift}% 85%, rgba(91, 63, 214, 0.28), transparent 70%)`,
        ].join(","),
        fontFamily: FONT,
        color: COLORS.text,
      }}
    >
      {children}
    </AbsoluteFill>
  );
};

// The arch from the app's header, scaled.
export const Logo: React.FC<{ size: number; color?: string }> = ({
  size,
  color = COLORS.light,
}) => (
  <div
    style={{
      width: size,
      height: size * 0.64,
      border: `${Math.max(3, size * 0.14)}px solid ${color}`,
      borderBottom: "none",
      borderRadius: `${size * 0.64}px ${size * 0.64}px 0 0`,
    }}
  />
);

export const gradientText: React.CSSProperties = {
  backgroundImage: `linear-gradient(90deg, ${COLORS.light}, ${COLORS.violet})`,
  WebkitBackgroundClip: "text",
  backgroundClip: "text",
  color: "transparent",
};
