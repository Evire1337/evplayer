// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createAudioGraph } from "./graph";

// The order of the sound path, on a stand-in for the browser's audio: it only remembers what
// is connected to what.

class FakeNode {
  to = new Set<FakeNode>();
  constructor(readonly name: string) {}
  connect(node: FakeNode): FakeNode {
    this.to.add(node);
    return node;
  }
  disconnect(node?: FakeNode): void {
    if (node) this.to.delete(node);
    else this.to.clear();
  }
}

const param = () => ({ value: 1, setTargetAtTime(v: number) { this.value = v; }, setValueAtTime(v: number) { this.value = v; }, cancelScheduledValues() {} });

let ctx: FakeContext;
class FakeContext {
  sampleRate = 100;
  currentTime = 0;
  state = "running";
  destination = new FakeNode("speakers");
  sources: FakeNode[] = [];
  audioWorklet = { addModule: () => Promise.resolve() };
  constructor() {
    ctx = this;
  }
  createGain = () => Object.assign(new FakeNode("gain"), { gain: param() });
  createBiquadFilter = () => Object.assign(new FakeNode("filter"), { type: "", frequency: param() });
  createConvolver = () => Object.assign(new FakeNode("reverb"), { buffer: null });
  createBuffer = (_channels: number, length: number) => ({ getChannelData: () => new Float32Array(length) });
  createMediaElementSource = () => {
    const node = new FakeNode("deck");
    this.sources.push(node);
    return node;
  };
}

class FakeWorklet extends FakeNode {
  parameters = new Map([["ratio", param()]]);
  constructor() {
    super("pitch");
  }
}

vi.mock("@/equalizer/eqAudio", () => ({ createEqBus: () => {
  const eq = new FakeNode("equalizer");
  return { input: eq, output: eq };
} }));

/** every way from a node to the speakers, by the parts that have a name of their own */
function ways(from: FakeNode): string[] {
  const walk = (node: FakeNode, path: string[]): string[] => {
    const here = node.name === "gain" || node.name === "filter" ? path : [...path, node.name];
    return node.name === "speakers" ? [here.join(" > ")] : [...node.to].flatMap((n) => walk(n, here));
  };
  return walk(from, []).sort();
}

describe("the sound path", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.stubGlobal("AudioContext", FakeContext);
    vi.stubGlobal("AudioWorkletNode", FakeWorklet);
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("goes from the decks to the equalizer, with the pitch and the reverb in between only while they are used", async () => {
    const graph = createAudioGraph([new Audio(), new Audio()]);
    await graph.ensure();
    const plain = ["deck > equalizer > speakers"];
    expect(ctx.sources.map(ways)).toEqual([plain, plain]);

    graph.apply({ pitchSemitones: 3, reverb: false, reverbAmount: 0.5 });
    expect(ways(ctx.sources[0])).toEqual(["deck > pitch > equalizer > speakers"]);

    graph.apply({ pitchSemitones: 3, reverb: true, reverbAmount: 0.5 });
    expect(ways(ctx.sources[1])).toEqual(["deck > pitch > equalizer > speakers", "deck > pitch > reverb > equalizer > speakers"]);

    graph.apply({ pitchSemitones: 0, reverb: false, reverbAmount: 0.5 });
    // the reverb's tail is let out first
    vi.advanceTimersByTime(3000);
    expect(ctx.sources.map(ways)).toEqual([plain, plain]);
  });
});
