import heroHive from "../assets/hero-hive.png";
import { useBeebStore } from "../store/useBeebStore";

const FOCUS_RING =
  "focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary";

export function EmptyState() {
  const setActiveView = useBeebStore((state) => state.setActiveView);

  return (
    <section className="flex flex-1 flex-col items-center justify-center gap-gutter-xl px-gutter-xl py-section text-center">
      <div className="w-full max-w-md rounded-xl border border-outline-variant bg-comb-tint p-gutter-md">
        <img
          src={heroHive}
          alt="A bee sitting on a honeycomb server box"
          className="mx-auto h-auto w-full max-w-sm object-contain mix-blend-multiply"
        />
      </div>
      <div className="flex max-w-md flex-col gap-gutter-sm">
        <h1 className="font-display text-headline-lg text-on-surface">
          Welcome to your local hive
        </h1>
        <p className="font-body text-body-lg text-on-surface-variant">
          Register an existing Minecraft server and Beeb will handle launching, live console,
          players, mods, and world backups from one place.
        </p>
      </div>
      <button
        type="button"
        onClick={() => setActiveView("new-server")}
        className={`inline-flex items-center justify-center gap-gutter-sm rounded border-b-2 border-primary-container bg-primary px-gutter-xl py-gutter-sm font-body text-label-lg text-on-primary transition-colors duration-[var(--motion-state)] ease-state hover:bg-primary-container active:translate-y-px ${FOCUS_RING}`}
      >
        <span className="material-symbols-outlined text-title-lg" aria-hidden="true">
          add
        </span>
        <span>Add Your First Server</span>
      </button>
    </section>
  );
}
