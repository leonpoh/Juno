import { describe, expect, it } from 'bun:test'
import { askShortcut, taskTitle } from './juno.helpers'

describe('taskTitle', () => {
  it('reads slugs as words and drops placeholder names', () => {
    expect(taskTitle('practice-shop-check')).toBe('Practice shop check')
    expect(taskTitle('Session on x.com', 'Task')).toBe('Task')
    expect(taskTitle('Buy a lamp')).toBe('Buy a lamp')
  })
})

describe('askShortcut', () => {
  it('sends card and CV asks to the page that fixes them', () => {
    expect(
      askShortcut({ headline: 'Add a card so your agent can pay' }),
    ).toEqual({
      label: 'Add a card',
      to: '/spending',
    })
    expect(
      askShortcut({
        headline: 'Add your CV and contact details so I can apply',
      }),
    ).toEqual({ label: 'Open Vault', to: '/vault' })
    expect(askShortcut({ headline: 'Pay S$42.90 at Shopee' })).toBeNull()
    expect(
      askShortcut({
        headline: 'Place the order?',
        detail: 'Paid with your saved test card.',
      }),
    ).toBeNull()
  })
})
