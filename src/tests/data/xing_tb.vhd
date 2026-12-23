library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

entity xing_tb is
end entity xing_tb;

architecture sim of xing_tb is
  signal clk_a, clk_b, lvl, go, lvl_o : std_logic := '0';
  signal gone : natural;
  signal pair : std_logic_vector(15 downto 0);
  signal count : unsigned(3 downto 0);
  signal done : boolean := false;
begin
  clk_a <= not clk_a after 5 ns when not done;
  clk_b <= not clk_b after 3.7 ns when not done;

  dut : entity work.xing
    port map (clk_a => clk_a, clk_b => clk_b, lvl_i => lvl, go_i => go, lvl_o => lvl_o, gone_o => gone, pair_o => pair, count_o => count);

  check : process (clk_b) is
    variable old, changes, wraps : natural := 0;
    variable last : std_logic_vector(15 downto 0) := x"00FF";
  begin
    if rising_edge(clk_b) then
      assert pair(15 downto 8) = not pair(7 downto 0) report "a bus in parts" severity failure;
      if pair /= last then
        changes := changes + 1;
      end if;
      last := pair;
      assert (to_integer(count) - old) mod 16 < 3 report "the counter jumps" severity failure;
      if to_integer(count) < old then
        wraps := wraps + 1;
      end if;
      old := to_integer(count);
    end if;
    if done'event and done then
      null;
    end if;
    if now > 3 us then
      assert changes > 20 and wraps > 10 report "it stands still" severity failure;
    end if;
  end process check;

  main : process is
  begin
    for i in 1 to 20 loop
      wait until rising_edge(clk_a);
      go <= '1';
      wait until rising_edge(clk_a);
      go <= '0';
      for k in 1 to 3 loop
        wait until rising_edge(clk_a);
      end loop;
    end loop;
    lvl <= '1';
    wait for 100 ns;
    assert lvl_o = '1' report "no level" severity failure;
    lvl <= '0';
    wait for 100 ns;
    assert lvl_o = '0' report "the level stays" severity failure;
    assert gone = 20 report "pulses: " & natural'image(gone) severity failure;
    wait for 2 us;
    report "all of it arrived";
    done <= true;
    wait;
  end process main;
end architecture sim;
