import { cn } from "@/lib/utils";
import {
  DEFAULT_GRADIENT_COLORS,
  DEFAULT_SOLID_COLOR,
  buildGradientBackground,
  sanitizeSolidColor,
  type GradientMode,
} from "@/lib/gradient";
import React from "react";
// react-doctor-disable-next-line react-doctor/use-lazy-motion -- tiny 72-line wrapper; LazyMotion restructuring is not worth it here
import { motion } from "motion/react";

// Static, rebuilt per-render before; hoisted so memoized children aren't invalidated.
const VARIANTS = {
  initial: {
    backgroundPosition: "0 50%",
  },
  animate: {
    backgroundPosition: ["0, 50%", "100% 50%", "0 50%"],
  },
};

export const BackgroundGradient = ({
  children,
  className,
  containerClassName,
  animate = true,
  style,
  colors = DEFAULT_GRADIENT_COLORS,
  mode = 'gradient',
  solidColor = DEFAULT_SOLID_COLOR,
  pill = false,
}: {
  children?: React.ReactNode;
  className?: string;
  containerClassName?: string;
  animate?: boolean;
  style?: React.CSSProperties;
  /** Corner glows: bottom-left, top-right, bottom-right, top-left. */
  colors?: readonly string[];
  /** 'gradient' animates the corner glows; 'solid' paints one flat color. */
  mode?: GradientMode;
  /** Frame hex used when mode is 'solid'. */
  solidColor?: string;
  /** Pill chip: fully-rounded ring that stays even at any size. Default matches rounded-2xl content. */
  pill?: boolean;
}) => {
  const isSolid = mode === 'solid';
  return (
    <div className={cn("relative p-0.5", containerClassName)}>
      <motion.div
        variants={animate ? VARIANTS : undefined}
        initial={animate ? "initial" : undefined}
        animate={animate ? "animate" : undefined}
        transition={
          animate
            ? {
                duration: 5,
                repeat: Infinity,
                repeatType: "reverse",
              }
            : undefined
        }
        style={{
          backgroundSize: animate && !isSolid ? "400% 400%" : undefined,
          // Longhands only: the motion sweep owns backgroundPosition, and mixing
          // in the `background` shorthand triggers styling bugs + React warnings.
          ...(isSolid
            ? {
                backgroundImage: "none",
                backgroundColor: sanitizeSolidColor(solidColor),
              }
            : {
                backgroundImage: buildGradientBackground(colors),
                backgroundColor: "transparent",
              }),
        }}
        className={cn(
          // 18px = 16px content radius (rounded-2xl) + 2px ring padding:
          // matched radii keep the ring uniformly thick around corners.
          // Pill mode is self-matching at any size (50% everywhere).
          pill
            ? "absolute inset-0 rounded-full z-1 will-change-transform"
            : "absolute inset-0 rounded-[18px] z-1 will-change-transform"
        )}
      />

      <div className={cn("relative z-10", className)} style={style}>
        {children}
      </div>
    </div>
  );
};
