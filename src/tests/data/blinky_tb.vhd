library ieee;
use ieee.std_logic_1164.all;
use std.env.all;

entity blinky_tb is
end entity blinky_tb;

architecture sim of blinky_tb is
  signal clk_s : std_logic := '0';
  signal rst_s : std_logic := '1';
  signal en_s  : std_logic := '0';
  signal q_s   : std_logic_vector(3 downto 0);
begin

  clk_s <= not clk_s after 5 ns;

  dut : entity work.blinky
    port map (
      clk_i => clk_s,
      rst_i => rst_s,
      en_i  => en_s,
      q_o   => q_s
    );

  stimulus : process
  begin
    wait for 22 ns;
    rst_s <= '0';
    wait for 20 ns;
    en_s <= '1';
    wait for 200 ns;
    report "the end";
    finish;
  end process stimulus;

end architecture sim;
