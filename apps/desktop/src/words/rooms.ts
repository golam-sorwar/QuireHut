import type { InjectionKey, Ref } from 'vue';
import type { Block } from './review';

/** Room before a block, and before the rows of a table, that begin on a new page. In pixels. */
export interface Room {
  push: number;
  rows: Record<number, number>;
  /** Room below a paragraph that goes on over pages nobody sees, in place of the gaps in it. */
  tail: number;
  /** Of a whole table or picture, with this room. */
  height: number;
}
export const roomKey: InjectionKey<(b: Block) => Room | undefined> = Symbol('room');
/** A block on pages that nobody sees and that are not beside those. */
export const farKey: InjectionKey<(b: Block) => boolean> = Symbol('far');
/** Dots of the screen for each pixel of the page. */
export const scaleKey: InjectionKey<Readonly<Ref<number>>> = Symbol('scale');
/** What the page of a block says about itself, where pages are shown. */
export const pageKey: InjectionKey<(i: number) => string | undefined> = Symbol('page');
