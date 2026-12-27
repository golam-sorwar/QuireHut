export interface WorkAction {
  label: string;
  run: () => void;
  disabled?: boolean;
}
