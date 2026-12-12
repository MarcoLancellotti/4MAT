import geometry from "./brand-geometry.json";

/** The same paths are exported to the stand-alone SVGs and the Windows artwork. */
export function Brand({ symbol = false }: { symbol?: boolean }) {
  return (
    <svg
      className={symbol ? "brand-small" : "brand-lockup"}
      viewBox={symbol ? "0 0 64 64" : geometry.viewBox}
      role="img"
      aria-label="4MAT"
      focusable="false"
    >
      <path data-brand-symbol="" d={geometry.mark} fill="var(--brand)" fillRule="evenodd"
        transform={symbol ? undefined : geometry.markTransform} />
      {!symbol && (
        <path data-brand-letters="" d={geometry.letters} fill="var(--brand-letters)"
          fillRule="evenodd" transform={geometry.lettersTransform} />
      )}
    </svg>
  );
}
