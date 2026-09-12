"use client";

import Color from "color";
import { PipetteIcon } from "lucide-react";
import { Slider } from "radix-ui";
import {
  type ComponentProps,
  createContext,
  type HTMLAttributes,
  memo,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { cn } from "@/lib/utils";

type ColorPickerContextValue = {
  hue: number;
  saturation: number;
  lightness: number;
  alpha: number;
  mode: string;
  setHue: (hue: number) => void;
  setSaturation: (saturation: number) => void;
  setLightness: (lightness: number) => void;
  setAlpha: (alpha: number) => void;
  setMode: (mode: string) => void;
  notifyColor: (h: number, s: number, l: number, a: number) => void;
};

const toRgbaTuple = (
  h: number,
  s: number,
  l: number,
  a: number
): [number, number, number, number] => {
  const rgba = Color.hsl(h, s, l)
    .alpha(a / 100)
    .rgb()
    .array();
  return [rgba[0], rgba[1], rgba[2], a / 100];
};

const ColorPickerContext = createContext<ColorPickerContextValue | undefined>(
  undefined
);

// eslint-disable-next-line react-refresh/only-export-components -- compound-component module (provider + hook + parts) is the intentional shadcn pattern; Fast Refresh still handles the components
export const useColorPicker = () => {
  const context = useContext(ColorPickerContext);

  if (!context) {
    throw new Error("useColorPicker must be used within a ColorPickerProvider");
  }

  return context;
};

export type ColorPickerProps = Omit<HTMLAttributes<HTMLDivElement>, 'onChange'> & {
  value?: Parameters<typeof Color>[0];
  defaultValue?: Parameters<typeof Color>[0];
  onChange?: (value: [number, number, number, number]) => void;
};

export const ColorPicker = ({
  value,
  defaultValue = "#000000",
  onChange,
  className,
  ...props
}: ColorPickerProps) => {
  // NOTE: no `||` fallbacks here — 0 is a valid channel (gray/red/black)
  // and must not fall through to the default color's channels.
  const selectedColor = Color(value ?? defaultValue);

  const [hue, setHue] = useState(() => selectedColor.hue());
  const [saturation, setSaturation] = useState(() => selectedColor.saturationl());
  const [lightness, setLightness] = useState(() => selectedColor.lightness());
  const [alpha, setAlpha] = useState(() => selectedColor.alpha() * 100);
  const [mode, setMode] = useState("hex");

  // Sync internal hsl state when the controlled value changes (hex -> hsl
  // channels, not rgb). Adjusted during render instead of an effect so no
  // cascading render pass is needed.
  const [syncedValue, setSyncedValue] = useState(value);
  if (value && value !== syncedValue) {
    setSyncedValue(value);
    const parsed = Color(value);
    const [h, s, l] = parsed.hsl().array();

    setHue(h);
    setSaturation(s);
    setLightness(l);
    setAlpha(parsed.alpha() * 100);
  }

  // Parent notification happens at each mutation site (pad, sliders, typed
  // input, eyedropper) with explicit values — never inferred from state in an
  // effect, so no emission can go stale or loop.
  const notifyColor = useCallback(
    (h: number, s: number, l: number, a: number) => {
      if (onChange) {
        onChange(toRgbaTuple(h, s, l, a));
      }
    },
    [onChange]
  );

  const contextValue = useMemo(
    () => ({
      hue,
      saturation,
      lightness,
      alpha,
      mode,
      setHue,
      setSaturation,
      setLightness,
      setAlpha,
      setMode,
      notifyColor,
    }),
    [hue, saturation, lightness, alpha, mode, setHue, setSaturation, setLightness, setAlpha, setMode, notifyColor]
  );

  return (
    <ColorPickerContext.Provider value={contextValue}>
      <div
        className={cn("flex size-full flex-col gap-4", className)}
        {...props}
      />
    </ColorPickerContext.Provider>
  );
};

export type ColorPickerSelectionProps = HTMLAttributes<HTMLDivElement>;

const clamp01 = (v: number) => Math.max(0, Math.min(1, v));

export const ColorPickerSelection = memo(
  ({ className, ...props }: ColorPickerSelectionProps) => {
    const containerRef = useRef<HTMLDivElement>(null);
    const [isDragging, setIsDragging] = useState(false);
    const { hue, saturation, lightness, alpha, setSaturation, setLightness, notifyColor } =
      useColorPicker();
    // Derived, never stored: pad drags, hex typing, and presets all funnel
    // through the shared hsl state, so the dot always lands on the color.
    const positionX = clamp01(saturation / 100);
    const topLightness = positionX < 0.01 ? 100 : 50 + 50 * (1 - positionX);
    const positionY = clamp01(1 - lightness / topLightness);

    const backgroundGradient = useMemo(() => {
      return `linear-gradient(0deg, rgba(0,0,0,1), rgba(0,0,0,0)),
            linear-gradient(90deg, rgba(255,255,255,1), rgba(255,255,255,0)),
            hsl(${hue}, 100%, 50%)`;
    }, [hue]);

    const updateFromClientCoords = useCallback(
      (clientX: number, clientY: number) => {
        if (!containerRef.current) {
          return;
        }
        const rect = containerRef.current.getBoundingClientRect();
        const x = clamp01((clientX - rect.left) / rect.width);
        const y = clamp01((clientY - rect.top) / rect.height);
        const nextSaturation = x * 100;
        const topLightness = x < 0.01 ? 100 : 50 + 50 * (1 - x);
        const nextLightness = topLightness * (1 - y);

        setSaturation(nextSaturation);
        setLightness(nextLightness);
        notifyColor(hue, nextSaturation, nextLightness, alpha);
      },
      [hue, alpha, notifyColor, setSaturation, setLightness]
    );

    const handlePointerMove = useCallback(
      (event: PointerEvent) => {
        if (!isDragging) {
          return;
        }
        updateFromClientCoords(event.clientX, event.clientY);
      },
      [isDragging, updateFromClientCoords]
    );

    useEffect(() => {
      const handlePointerUp = () => setIsDragging(false);

      if (isDragging) {
        window.addEventListener("pointermove", handlePointerMove);
        window.addEventListener("pointerup", handlePointerUp);
      }

      return () => {
        window.removeEventListener("pointermove", handlePointerMove);
        window.removeEventListener("pointerup", handlePointerUp);
      };
    }, [isDragging, handlePointerMove]);

    return (
      <div
        className={cn("relative size-full cursor-crosshair rounded", className)}
        onPointerDown={(e) => {
          e.preventDefault();
          setIsDragging(true);
          updateFromClientCoords(e.clientX, e.clientY);
        }}
        ref={containerRef}
        style={{
          background: backgroundGradient,
        }}
        {...props}
      >
        <div
          className="-translate-x-1/2 -translate-y-1/2 pointer-events-none absolute h-4 w-4 rounded-full border-2 border-white"
          style={{
            left: `${positionX * 100}%`,
            top: `${positionY * 100}%`,
            boxShadow: "0 0 0 1px rgba(0,0,0,0.5)",
          }}
        />
      </div>
    );
  }
);

ColorPickerSelection.displayName = "ColorPickerSelection";

export type ColorPickerHueProps = ComponentProps<typeof Slider.Root>;

export const ColorPickerHue = ({
  className,
  ...props
}: ColorPickerHueProps) => {
  const { hue, saturation, lightness, alpha, setHue, notifyColor } = useColorPicker();

  return (
    <Slider.Root
      className={cn("relative flex h-4 w-full touch-none", className)}
      max={360}
      onValueChange={([nextHue]) => {
        setHue(nextHue);
        notifyColor(nextHue, saturation, lightness, alpha);
      }}
      step={1}
      value={[hue]}
      {...props}
    >
      <Slider.Track className="relative my-0.5 h-3 w-full grow rounded-full bg-[linear-gradient(90deg,#FF0000,#FFFF00,#00FF00,#00FFFF,#0000FF,#FF00FF,#FF0000)]">
        <Slider.Range className="absolute h-full" />
      </Slider.Track>
      <Slider.Thumb className="block h-4 w-4 rounded-full border border-primary/50 bg-background shadow transition-colors focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-ring disabled:pointer-events-none disabled:opacity-50" />
    </Slider.Root>
  );
};

export type ColorPickerAlphaProps = ComponentProps<typeof Slider.Root>;

export const ColorPickerAlpha = ({
  className,
  ...props
}: ColorPickerAlphaProps) => {
  const { hue, saturation, lightness, alpha, setAlpha, notifyColor } = useColorPicker();

  return (
    <Slider.Root
      className={cn("relative flex h-4 w-full touch-none", className)}
      max={100}
      onValueChange={([nextAlpha]) => {
        setAlpha(nextAlpha);
        notifyColor(hue, saturation, lightness, nextAlpha);
      }}
      step={1}
      value={[alpha]}
      {...props}
    >
      <Slider.Track className="relative my-0.5 h-3 w-full grow rounded-full bg-[url('data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAABAAAAAQCAYAAAAf8/9hAAAAMUlEQVQ4T2NkYGAQYcAP3uCTZhw1gGGYhAGBZIA/nYDCgBDAm9BGDWAAJyRCgLaBCAAgXwixzAS0pgAAAABJRU5ErkJggg==')] bg-center bg-repeat-x dark:bg-[url('data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAABAAAAAQCAYAAAAf8/9hAAAALklEQVR4nGP8+vWrCAMewM3N/QafPBM+SWLAqAGDwQBGQgoIpZOB98KoAVQwAADxzQcSVIRCfQAAAABJRU5ErkJggg==')]">
        <div className="absolute inset-0 rounded-full bg-linear-to-r from-transparent to-black/50 dark:to-white/50" />
        <Slider.Range className="absolute h-full rounded-full bg-transparent" />
      </Slider.Track>
      <Slider.Thumb className="block h-4 w-4 rounded-full border border-primary/50 bg-background shadow transition-colors focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-ring disabled:pointer-events-none disabled:opacity-50" />
    </Slider.Root>
  );
};

export type ColorPickerEyeDropperProps = ComponentProps<typeof Button>;

export const ColorPickerEyeDropper = ({
  className,
  ...props
}: ColorPickerEyeDropperProps) => {
  const { setHue, setSaturation, setLightness, setAlpha, notifyColor } = useColorPicker();

  const handleEyeDropper = async () => {
    try {
      // @ts-expect-error - EyeDropper API is experimental
      const eyeDropper = new EyeDropper();
      const result = await eyeDropper.open();
      const color = Color(result.sRGBHex);
      const [h, s, l] = color.hsl().array();

      setHue(h);
      setSaturation(s);
      setLightness(l);
      setAlpha(100);
      notifyColor(h, s, l, 100);
    } catch (error) {
      console.error("EyeDropper failed:", error);
    }
  };

  return (
    <Button
      className={cn("shrink-0 text-muted-foreground", className)}
      onClick={handleEyeDropper}
      size="icon"
      type="button"
      variant="outline"
      {...props}
    >
      <PipetteIcon size={16} />
    </Button>
  );
};

export type ColorPickerOutputProps = ComponentProps<typeof SelectTrigger>;

const formats = ["hex", "rgb", "css", "hsl"];

export const ColorPickerOutput = ({ ...props }: ColorPickerOutputProps) => {
  const { mode, setMode } = useColorPicker();

  return (
    <Select onValueChange={(value) => setMode(value ?? 'hex')} value={mode}>
      <SelectTrigger className="h-8 w-20 shrink-0 text-xs" {...props}>
        <SelectValue placeholder="Mode" />
      </SelectTrigger>
      <SelectContent>
        {formats.map((format) => (
          <SelectItem className="text-xs" key={format} value={format}>
            {format.toUpperCase()}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
};

type PercentageInputProps = ComponentProps<typeof Input>;

const PercentageInput = ({ className, ...props }: PercentageInputProps) => {
  return (
    <div className="relative">
      <Input
        readOnly
        type="text"
        {...props}
        className={cn(
          "h-8 w-13 rounded-l-none bg-secondary px-2 text-xs shadow-none",
          className
        )}
      />
      <span className="-translate-y-1/2 absolute top-1/2 right-2 text-muted-foreground text-xs">
        %
      </span>
    </div>
  );
};

export type ColorPickerFormatProps = HTMLAttributes<HTMLDivElement>;

export const ColorPickerFormat = ({
  className,
  ...props
}: ColorPickerFormatProps) => {
  const {
    hue,
    saturation,
    lightness,
    alpha,
    mode,
    setHue,
    setSaturation,
    setLightness,
    setAlpha,
    notifyColor,
  } = useColorPicker();
  const color = Color.hsl(hue, saturation, lightness, alpha / 100);
  // Free-typing needs a draft: intermediates ("#", "#ff0") don't parse, and a
  // strictly-controlled field would snap back and eat keystrokes.
  const [draft, setDraft] = useState<string | null>(null);

  if (mode === "hex") {
    const hex = color.hex();

    return (
      <div
        className={cn(
          "-space-x-px relative flex w-full items-center rounded-md shadow-sm",
          className
        )}
        {...props}
      >
        <Input
          className="h-8 rounded-r-none bg-secondary px-2 text-xs shadow-none"
          type="text"
          value={draft ?? hex}
          onChange={(e) => {
            const text = e.target.value;
            setDraft(text);
            try {
              const parsed = Color(text);
              const [h, s, l] = parsed.hsl().array();
              const a = parsed.alpha() * 100;
              setHue(h);
              setSaturation(s);
              setLightness(l);
              setAlpha(a);
              notifyColor(h, s, l, a);
            } catch {
              // ignore invalid intermediates until the text parses
            }
          }}
          onBlur={() => setDraft(null)}
        />
        <PercentageInput value={alpha} />
      </div>
    );
  }

  if (mode === "rgb") {
    const rgb = color
      .rgb()
      .array()
      .map((value) => Math.round(value));

    return (
      <div
        className={cn(
          "-space-x-px flex items-center rounded-md shadow-sm",
          className
        )}
        {...props}
      >
        {(["Red", "Green", "Blue"] as const).map((channel, index) => (
          <Input
            className={cn(
              "h-8 rounded-r-none bg-secondary px-2 text-xs shadow-none",
              index && "rounded-l-none",
              className
            )}
            key={channel}
            readOnly
            type="text"
            value={rgb[index]}
          />
        ))}
        <PercentageInput value={alpha} />
      </div>
    );
  }

  if (mode === "css") {
    const rgb = color
      .rgb()
      .array()
      .map((value) => Math.round(value));

    return (
      <div className={cn("w-full rounded-md shadow-sm", className)} {...props}>
        <Input
          className="h-8 w-full bg-secondary px-2 text-xs shadow-none"
          readOnly
          type="text"
          value={`rgba(${rgb.join(", ")}, ${alpha}%)`}
          {...props}
        />
      </div>
    );
  }

  if (mode === "hsl") {
    const hsl = color
      .hsl()
      .array()
      .map((value) => Math.round(value));

    return (
      <div
        className={cn(
          "-space-x-px flex items-center rounded-md shadow-sm",
          className
        )}
        {...props}
      >
        {(["Hue", "Saturation", "Lightness"] as const).map((channel, index) => (
          <Input
            className={cn(
              "h-8 rounded-r-none bg-secondary px-2 text-xs shadow-none",
              index && "rounded-l-none",
              className
            )}
            key={channel}
            readOnly
            type="text"
            value={hsl[index]}
          />
        ))}
        <PercentageInput value={alpha} />
      </div>
    );
  }

  return null;
};
