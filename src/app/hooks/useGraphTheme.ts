import { useGraphStore } from '../stores/graphStore';
import { getGraphTheme } from '../utils/graphThemeConfig';

export function useGraphTheme() {
  return useGraphStore(state => getGraphTheme(state.graphTheme));
}
