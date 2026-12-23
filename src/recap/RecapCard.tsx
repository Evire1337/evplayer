import logo from "@/logo.svg";
import { IconClose } from "@/ui/components/Icons";
import { Shell } from "./art";
import { defaultYear, isRecapSeason } from "./recap";
import { hideRecapCard, openRecap, useRecap } from "./store";

/** Home in December and January: the way into «Итоги года»; closed, it is back in a year */
export default function RecapCard() {
  const hidden = useRecap((s) => s.hidden);
  const year = defaultYear();
  if (!isRecapSeason() || hidden === year) return null;
  return (
    <section className="recap-card">
      <button type="button" className="recap-card-open" onClick={() => openRecap(year)}>
        <Shell />
        <img src={logo} alt="" className="recap-card-snail" draggable={false} />
        <span className="recap-card-title">{`Ваш ${year} в EvPlayer`}</span>
        <span className="recap-card-go">Смотреть итоги</span>
      </button>
      <button type="button" className="recap-card-close" aria-label="Спрятать до следующего года" data-tip="Спрятать до следующего года" onClick={() => hideRecapCard(year)}><IconClose size={16} /></button>
    </section>
  );
}
