// A page that asks something waits here, under the address, while it stays in view. Its words are only ever text.
const askBar = byId('askBar');
const askName = byId('askName');
const askValue = byId('askValue');
const asks = {
  alert: {title:site => site + ' says', yes:'OK'},
  confirm: {title:site => site + ' says', yes:'OK', no:'Cancel'},
  prompt: {title:site => site + ' asks', yes:'OK', no:'Cancel', value:'Your answer'},
  leave: {title:() => 'Leave this page?', text:'Changes you made may not be saved.', yes:'Leave', no:'Stay'},
  password: {title:site => 'Sign in to ' + site, yes:'Sign in', no:'Cancel', name:'User name', value:'Password'},
  location: {title:site => site + ' wants to know your location', yes:'Allow', no:'Don’t allow'},
  notifications: {title:site => site + ' wants to show notifications', yes:'Allow', no:'Don’t allow'}
};
let questions = [];
window.askPage = question => {
  if (!asks[question.kind]) return send('answer:' + question.tab + ':' + question.id + ':no');
  questions.push(question);
  if (questions.length === 1) showQuestion();
};
function showQuestion() {
  const question = questions[0];
  askBar.hidden = !question;
  if (!question) return reportChrome();
  closePopup();
  const ask = asks[question.kind];
  byId('askTitle').textContent = ask.title(question.site || 'This page');
  byId('askText').textContent = ask.text ?? question.text;
  byId('askText').hidden = !byId('askText').textContent;
  askName.hidden = !ask.name;
  askValue.hidden = !ask.value;
  askValue.type = question.kind === 'password' ? 'password' : 'text';
  askName.value = '';
  askValue.value = question.preset ?? '';
  askValue.placeholder = ask.value ?? '';
  askValue.setAttribute('aria-label', ask.value ?? '');
  byId('askNo').hidden = !ask.no;
  byId('askNo').textContent = ask.no ?? '';
  byId('askYes').textContent = ask.yes;
  reportChrome();
  // A request for access must not catch a key that was meant for something else.
  (ask.name ? askName : ask.value ? askValue : ask.no && question.kind !== 'confirm' ? byId('askNo') : byId('askYes')).focus();
}
function answerQuestion(yes) {
  const question = questions.shift();
  if (!question) return;
  const reply = !yes ? 'no' : question.kind === 'password' ? 'password:' + JSON.stringify([askName.value, askValue.value]) :
    question.kind === 'prompt' ? 'text:' + askValue.value : 'yes';
  askName.value = askValue.value = '';
  send('answer:' + question.tab + ':' + question.id + ':' + reply);
  showQuestion();
}
// The engine already answered No for a page that went away.
function forgetQuestions(gone) {
  const left = questions.filter(question => !gone(question));
  if (left.length === questions.length) return;
  questions = left;
  showQuestion();
}
byId('askYes').onclick = () => answerQuestion(true);
byId('askNo').onclick = () => answerQuestion(false);
askBar.addEventListener('keydown', event => {
  if (event.isComposing || event.keyCode === 229) return;
  if (event.key === 'Escape') answerQuestion(false);
  else if (event.key === 'Enter' && event.target.matches('input')) answerQuestion(true);
  else return;
  event.preventDefault();
  event.stopPropagation();
});
