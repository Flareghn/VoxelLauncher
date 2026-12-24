import santaHat from "../assets/santa-hat.png";

export function LogoMark({ size = 24, glow = false, festive = true }: { size?: number; glow?: boolean; festive?: boolean }) {
  return (
    <span className="relative inline-block shrink-0 overflow-visible" style={{ width: size, height: size }}>
      <svg
        viewBox="0 0 32 32"
        width={size}
        height={size}
        style={glow ? { filter: "drop-shadow(0 0 8px rgb(var(--accent) / 0.8))" } : undefined}
        aria-hidden
      >
        <path d="M16 2.5 28.5 9.75 16 17 3.5 9.75Z" style={{ fill: "color-mix(in srgb, rgb(var(--accent)), white 45%)" }} />
        <path d="M3.5 9.75 16 17v12.5L3.5 22.25Z" style={{ fill: "rgb(var(--accent))" }} />
        <path d="M28.5 9.75 16 17v12.5l12.5-7.25Z" style={{ fill: "rgb(var(--accent-dark))" }} />
      </svg>
      {festive && (
        <img
          src={santaHat}
          alt=""
          aria-hidden
          className="pointer-events-none absolute select-none object-contain"
          style={{
            width: size * 0.62,
            height: "auto",
            right: -(size * 0.16),
            top: -(size * 0.04),
          }}
        />
      )}
    </span>
  );
}
