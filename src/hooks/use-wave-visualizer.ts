import { useRef, useState, useEffect, useCallback } from 'react';
import {
  type AnimationPlaybackControlsWithThen,
  type ValueAnimationTransition,
  animate,
  useMotionValue,
  useMotionValueEvent,
  useReducedMotion,
} from 'motion/react';

/** Wave animation states. Not every state is reachable from the daemon mapping. */
export type VisualizerState =
  | 'disconnected'
  | 'connecting'
  | 'initializing'
  | 'listening'
  | 'thinking'
  | 'speaking';

const DEFAULT_SPEED = 5;
const DEFAULT_AMPLITUDE = 0.025;
const DEFAULT_FREQUENCY = 10;
const DEFAULT_TRANSITION: ValueAnimationTransition = { duration: 0.2, ease: 'easeOut' };
const REDUCED_MOTION_TRANSITION: ValueAnimationTransition = { duration: 0 };

/** Wave speed is a pure function of state; the `speaking`/default branch also covers an absent state. */
function speedForState(state?: VisualizerState): number {
  switch (state) {
    case 'disconnected':
    case 'listening':
      return DEFAULT_SPEED;
    case 'thinking':
    case 'connecting':
    case 'initializing':
      return DEFAULT_SPEED * 4;
    case 'speaking':
    default:
      return DEFAULT_SPEED * 2;
  }
}

function useAnimatedValue<T>(initialValue: T) {
  const [value, setValue] = useState(initialValue);
  const motionValue = useMotionValue(initialValue);
  const controlsRef = useRef<AnimationPlaybackControlsWithThen | null>(null);
  useMotionValueEvent(motionValue, 'change', (value) => setValue(value as T));

  const animateFn = useCallback(
    (targetValue: T | T[], transition: ValueAnimationTransition) => {
      controlsRef.current = animate(motionValue, targetValue, transition);
    },
    [motionValue],
  );

  return { value, controls: controlsRef, animate: animateFn };
}

interface UseWaveVisualizerArgs {
  state?: VisualizerState;
  volume?: number;
}

export function useWaveVisualizer({
  state,
  volume,
}: UseWaveVisualizerArgs) {
  const { value: amplitude, animate: animateAmplitude } = useAnimatedValue(DEFAULT_AMPLITUDE);
  const { value: frequency, animate: animateFrequency } = useAnimatedValue(DEFAULT_FREQUENCY);
  const { value: opacity, animate: animateOpacity } = useAnimatedValue(1.0);
  const shouldReduceMotion = useReducedMotion();

  const speed = speedForState(state);
  const resolvedVolume = volume ?? 0;

  useEffect(() => {
    const transition = shouldReduceMotion ? REDUCED_MOTION_TRANSITION : DEFAULT_TRANSITION;
    const pulseTransition = shouldReduceMotion
      ? REDUCED_MOTION_TRANSITION
      : { duration: 0.75, repeat: Infinity, repeatType: 'mirror' as const };
    const fastPulseTransition = shouldReduceMotion
      ? REDUCED_MOTION_TRANSITION
      : { duration: 0.4, repeat: Infinity, repeatType: 'mirror' as const };

    switch (state) {
      case 'disconnected':
        animateAmplitude(0, transition);
        animateFrequency(0, transition);
        animateOpacity(1.0, transition);
        return;
      case 'listening':
        animateAmplitude(DEFAULT_AMPLITUDE, transition);
        animateFrequency(DEFAULT_FREQUENCY, transition);
        animateOpacity([1.0, 0.3], pulseTransition);
        return;
      case 'thinking':
      case 'connecting':
      case 'initializing':
        animateAmplitude(DEFAULT_AMPLITUDE / 4, transition);
        animateFrequency(DEFAULT_FREQUENCY * 4, transition);
        animateOpacity([1.0, 0.3], fastPulseTransition);
        return;
      case 'speaking':
      default:
        animateAmplitude(DEFAULT_AMPLITUDE, transition);
        animateFrequency(DEFAULT_FREQUENCY, transition);
        animateOpacity(1.0, transition);
        return;
    }
  }, [state, animateAmplitude, animateFrequency, animateOpacity, shouldReduceMotion]);

  useEffect(() => {
    if (state === 'speaking' && !shouldReduceMotion) {
      animateAmplitude(0.015 + 0.4 * resolvedVolume, { duration: 0 });
      animateFrequency(20 + 60 * resolvedVolume, { duration: 0 });
    } else if (shouldReduceMotion) {
      // No volume-driven animation when user prefers reduced motion
      animateAmplitude(DEFAULT_AMPLITUDE, REDUCED_MOTION_TRANSITION);
      animateFrequency(DEFAULT_FREQUENCY, REDUCED_MOTION_TRANSITION);
    }
  }, [state, resolvedVolume, animateAmplitude, animateFrequency, shouldReduceMotion]);

  return {
    speed: shouldReduceMotion ? 0 : speed,
    amplitude: shouldReduceMotion ? DEFAULT_AMPLITUDE : amplitude,
    frequency: shouldReduceMotion ? 0 : frequency,
    opacity,
  };
}
