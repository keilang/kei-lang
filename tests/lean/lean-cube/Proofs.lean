import KeiObligations
open Classical

theorem cube_diff_postcondition_31564488f6cc9bfc : KeiObligations.cube_diff_postcondition_31564488f6cc9bfc := by
  intro n _ _ h0 _
  have hq : n = 6 * (n / 6) + n % 6 := by omega
  have hr : n % 6 = 0 ∨ n % 6 = 1 ∨ n % 6 = 2 ∨ n % 6 = 3 ∨ n % 6 = 4 ∨ n % 6 = 5 := by omega
  generalize n / 6 = q at hq
  have hnn : 0 ≤ n * n * n - n := by
    have h2 : 0 ≤ n * n - 1 ∨ n = 0 := by
      by_cases h : n = 0
      · exact Or.inr h
      · have : 1 ≤ n := by omega
        have := Int.mul_le_mul this this (by omega) (by omega)
        omega
    rcases h2 with h2 | h2
    · have := Int.mul_nonneg h0 h2
      grind
    · subst h2; decide
  rw [Int.tmod_eq_emod_of_nonneg hnn]
  rcases hr with r | r | r | r | r | r <;> rw [r] at hq <;> subst hq <;> grind
