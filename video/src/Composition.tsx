import { linearTiming, TransitionSeries } from "@remotion/transitions";
import { fade } from "@remotion/transitions/fade";
import { CalculateMetadataFunction, Composition, Folder } from "remotion";
import { Demo, FADE, FPS, loadDemo, plan } from "./data";
import { Outro } from "./Outro";
import { Screen } from "./Screen";
import { Title } from "./Title";

type Props = { demo: Demo | null };

// Every composition reads the take from public/demo/demo.json, and its
// length follows from the take.
const withDemo =
  (part: "total" | "title" | "outro"): CalculateMetadataFunction<Props> =>
  async ({ abortSignal }) => {
    const demo = await loadDemo(abortSignal);
    const cut = plan(demo);
    const frames = { total: cut.totalFrames, title: cut.titleFrames, outro: cut.outroFrames }[part];
    return { durationInFrames: frames, props: { demo } };
  };

export const BridgeDemo: React.FC<Props> = ({ demo }) => {
  if (!demo) return null;
  const cut = plan(demo);
  return (
    <TransitionSeries>
      <TransitionSeries.Sequence name="Title" durationInFrames={cut.titleFrames}>
        <Title plan={cut} />
      </TransitionSeries.Sequence>
      <TransitionSeries.Transition presentation={fade()} timing={linearTiming({ durationInFrames: FADE })} />
      <TransitionSeries.Sequence name="Screen" durationInFrames={cut.screenFrames}>
        <Screen demo={demo} plan={cut} />
      </TransitionSeries.Sequence>
      <TransitionSeries.Transition presentation={fade()} timing={linearTiming({ durationInFrames: FADE })} />
      <TransitionSeries.Sequence name="Outro" durationInFrames={cut.outroFrames}>
        <Outro plan={cut} />
      </TransitionSeries.Sequence>
    </TransitionSeries>
  );
};

const TitleCard: React.FC<Props> = ({ demo }) => (demo ? <Title plan={plan(demo)} /> : null);
const OutroCard: React.FC<Props> = ({ demo }) => (demo ? <Outro plan={plan(demo)} /> : null);

const size = { width: 1920, height: 1080, fps: FPS, durationInFrames: 300 };

export const MyComposition = () => (
  <>
    <Composition
      id="BridgeDemo"
      component={BridgeDemo}
      {...size}
      defaultProps={{ demo: null }}
      calculateMetadata={withDemo("total")}
    />
    <Folder name="Scenes">
      <Composition
        id="TitleCard"
        component={TitleCard}
        {...size}
        defaultProps={{ demo: null }}
        calculateMetadata={withDemo("title")}
      />
      <Composition
        id="OutroCard"
        component={OutroCard}
        {...size}
        defaultProps={{ demo: null }}
        calculateMetadata={withDemo("outro")}
      />
    </Folder>
  </>
);
