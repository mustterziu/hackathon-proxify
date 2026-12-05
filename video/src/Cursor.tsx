import { Easing, interpolate } from "remotion";
import { Pointer } from "./data";
import { COLORS } from "./theme";

// How long the cursor takes to glide to its next target, at most, and how
// long it idles before it fades out.
const MOVE_MS = 700;
const IDLE_MS = 3200;
const RIPPLE_MS = 520;

const glide = Easing.bezier(0.65, 0, 0.35, 1);

// When the cursor reaches each target. A target that comes right after the
// previous one (typing straight after a page load) is reached a little late
// rather than with a jump.
const arrive = (points: Pointer[]): Pointer[] => {
  const out: Pointer[] = [];
  for (const p of points) {
    const prev = out[out.length - 1];
    out.push({ ...p, at: prev ? Math.max(p.at, prev.at + 450) : p.at });
  }
  return out;
};

// Where the cursor is at `ms` of the recording, in recording pixels, and how
// visible it is.
const locate = (points: Pointer[], ms: number) => {
  const next = points.findIndex((p) => p.at > ms);
  const target = next === -1 ? points[points.length - 1] : points[next];
  const prev = next === -1 ? target : next === 0 ? undefined : points[next - 1];
  // Before the first target, come in from below and to the left.
  const from = prev ?? { at: target.at - MOVE_MS - 400, x: target.x - 220, y: target.y + 160 };
  const start = Math.max(from.at + 250, target.at - MOVE_MS);
  const t = next === -1 ? 1 : glide(interpolate(ms, [start, target.at], [0, 1], { extrapolateLeft: "clamp", extrapolateRight: "clamp" }));
  const x = from.x + (target.x - from.x) * t;
  const y = from.y + (target.y - from.y) * t;
  // Visible while moving and for a while after; faded out when idle.
  const shown = Math.max(
    interpolate(ms, [start - 300, start], [0, 1], { extrapolateLeft: "clamp", extrapolateRight: "clamp" }),
    prev
      ? interpolate(ms, [prev.at + IDLE_MS, prev.at + IDLE_MS + 400], [1, 0], {
          extrapolateLeft: "clamp",
          extrapolateRight: "clamp",
        })
      : 0,
  );
  return { x, y, opacity: next === -1 ? shown : Math.min(1, shown) };
};

// The pointer drawn over the recording, which has none of its own, with a
// ripple on each click. `scale` maps recording pixels to the frame.
export const Cursor: React.FC<{ points: Pointer[]; ms: number; scale: number }> = ({
  points: raw,
  ms,
  scale,
}) => {
  if (raw.length === 0) return null;
  const points = arrive(raw);
  const { x, y, opacity } = locate(points, ms);
  const ripples = points.filter((p) => p.click && ms >= p.at && ms < p.at + RIPPLE_MS);

  return (
    <>
      {ripples.map((p) => (
        <div
          key={p.at}
          style={{
            position: "absolute",
            left: p.x * scale,
            top: p.y * scale,
            width: 56,
            height: 56,
            marginLeft: -28,
            marginTop: -28,
            borderRadius: 28,
            border: `3px solid ${COLORS.accent}`,
            backgroundColor: "rgba(49, 87, 213, 0.18)",
            scale: interpolate(ms - p.at, [0, RIPPLE_MS], [0.3, 1.25], {
              easing: Easing.out(Easing.cubic),
            }),
            opacity: interpolate(ms - p.at, [0, RIPPLE_MS], [0.9, 0]),
          }}
        />
      ))}
      <svg
        width={30}
        height={30}
        viewBox="0 0 24 24"
        style={{
          position: "absolute",
          left: x * scale - 4,
          top: y * scale - 2,
          opacity,
          filter: "drop-shadow(0 2px 3px rgba(0, 0, 0, 0.35))",
          scale: ripples.length
            ? interpolate(ms - ripples[ripples.length - 1].at, [0, 120, 260], [1, 0.86, 1], {
                extrapolateRight: "clamp",
              })
            : 1,
        }}
      >
        <path
          d="M4 2.5 L4 19.5 L8.6 15.3 L11.6 21.6 L14.4 20.4 L11.5 14.2 L17.6 14.2 Z"
          fill="#ffffff"
          stroke="#111827"
          strokeWidth={1.4}
          strokeLinejoin="round"
        />
      </svg>
    </>
  );
};
