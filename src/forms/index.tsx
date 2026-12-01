import RoutineForm from "../RoutineForm";
import Csc from "./Csc";
import Journal from "./Journal";
import { Review } from "./Review";
import { Triage } from "./Triage";
import { Bow, Eow } from "./Week";

/** The screen for a routine that runs as a form (`/routine/<name>`). */
export default function Form({ name }: { name: string }) {
  switch (name) {
    case "bod": case "eod": return <RoutineForm key={name} kind={name} />;
    case "journal": return <Journal />;
    case "csc": return <Csc />;
    case "bow": return <Bow />;
    case "eow": return <Eow />;
    case "inbox": case "backlog": return <Triage key={name} kind={name} />;
    case "bom": case "boq": return <Review key={name} kind={name} />;
    default: return <p className="mx-meta">There's no form with that name.</p>;
  }
}
