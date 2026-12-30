import { paragraph } from './layout';
import type { Block } from './review';
import { note } from './runs';

// Known English typos only. An unfamiliar word is not evidence of a mistake.
const corrections = new Map([
  ['accomodate', 'accommodate'],
  ['acheive', 'achieve'],
  ['acrosss', 'across'],
  ['actualy', 'actually'],
  ['adress', 'address'],
  ['adn', 'and'],
  ['agian', 'again'],
  ['alot', 'a lot'],
  ['apparant', 'apparent'],
  ['arguement', 'argument'],
  ['availble', 'available'],
  ['becuase', 'because'],
  ['beleive', 'believe'],
  ['buisness', 'business'],
  ['bussiness', 'business'],
  ['comming', 'coming'],
  ['definately', 'definitely'],
  ['definitly', 'definitely'],
  ['diferent', 'different'],
  ['documant', 'document'],
  ['docuemnt', 'document'],
  ['enviroment', 'environment'],
  ['exampel', 'example'],
  ['finaly', 'finally'],
  ['freind', 'friend'],
  ['goverment', 'government'],
  ['grammer', 'grammar'],
  ['happend', 'happened'],
  ['hte', 'the'],
  ['immediatly', 'immediately'],
  ['independant', 'independent'],
  ['inforamtion', 'information'],
  ['langauge', 'language'],
  ['mispell', 'misspell'],
  ['mispelled', 'misspelled'],
  ['mispelling', 'misspelling'],
  ['neccessary', 'necessary'],
  ['necesary', 'necessary'],
  ['occured', 'occurred'],
  ['occurence', 'occurrence'],
  ['peice', 'piece'],
  ['peopel', 'people'],
  ['pleasent', 'pleasant'],
  ['priviledge', 'privilege'],
  ['probaly', 'probably'],
  ['recieve', 'receive'],
  ['recieved', 'received'],
  ['recieving', 'receiving'],
  ['recomend', 'recommend'],
  ['refered', 'referred'],
  ['relevent', 'relevant'],
  ['seperate', 'separate'],
  ['sentance', 'sentence'],
  ['similiar', 'similar'],
  ['speling', 'spelling'],
  ['sucess', 'success'],
  ['sucessful', 'successful'],
  ['teh', 'the'],
  ['thier', 'their'],
  ['thsi', 'this'],
  ['tommorow', 'tomorrow'],
  ['tommorrow', 'tomorrow'],
  ['tounge', 'tongue'],
  ['untill', 'until'],
  ['wierd', 'weird'],
  ['wihch', 'which'],
  ['wiht', 'with'],
  ['writen', 'written'],
  ['writting', 'writing'],
  ['yuo', 'you'],
]);

/** Walk the original once, keeping just the current suggestion even for very repetitive text. */
export function* spellingIssues(blocks: Block[], ignored: ReadonlySet<string>) {
  for (const [i, block] of blocks.entries()) {
    // Don't attribute a correction to the author of an existing review mark.
    if (!paragraph(block) || block.hidden || block.comment || block.before !== undefined) continue;
    const runs = block.runs ?? [];
    let run = 0,
      end = runs[0]?.text.length ?? 0;
    // Consume fields and inline code whole. Only ordinary punctuation may surround a word.
    for (const token of block.text.matchAll(/\[\[[^\]\n]{0,128}\]\]|`[^`\n]*`|[^\s`\[]+/gu)) {
      if (token[0].length > 64) continue;
      const word = /^[(“‘"']*([a-z]+|[A-Z][a-z]+|[A-Z]+)[.,;:!?)"'’”]*$/.exec(token[0])?.[1];
      if (!word) continue;
      const key = word.toLowerCase(),
        fix = corrections.get(key);
      if (!fix || ignored.has(key)) continue;
      const at = token.index + token[0].indexOf(word);
      if (runs.length) {
        while (run < runs.length && end <= at) end += runs[++run]?.text.length ?? 0;
        const piece = runs[run];
        if (!piece || end < at + word.length || piece.link || piece.field || piece.picture || note(piece)) continue;
      }
      const replacement =
        word === key ? fix : word === word.toUpperCase() ? fix.toUpperCase() : fix[0]!.toUpperCase() + fix.slice(1);
      yield { i, at, word, replacement };
    }
  }
}
