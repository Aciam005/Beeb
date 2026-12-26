export function Hexagon({
  className = "",
  outline = false,
}: {
  className?: string;
  outline?: boolean;
}) {
  return (
    <svg
      viewBox="0 0 24 24"
      className={className}
      fill={outline ? "none" : "currentColor"}
      stroke={outline ? "currentColor" : "none"}
      strokeWidth={outline ? 2 : undefined}
      aria-hidden="true"
    >
      <path d="M12 2L20.66 7V17L12 22L3.34 17V7L12 2Z" />
    </svg>
  );
}
