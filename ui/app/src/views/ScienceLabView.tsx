import { ScienceLabPanel } from '../components/ScienceLabPanel';

interface Props {
  reorganiseMode?: boolean;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function ScienceLabView({ reorganiseMode = false, onNotify }: Props) {
  return <ScienceLabPanel reorganiseMode={reorganiseMode} onNotify={onNotify} />;
}
