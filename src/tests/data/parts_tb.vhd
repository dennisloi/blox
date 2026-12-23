library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

entity parts_tb is
end entity parts_tb;

architecture sim of parts_tb is
  signal clk_s, any_s : std_logic := '0';
  signal rst_s : std_logic := '1';
  signal in_s  : std_logic_vector(15 downto 0) := x"0102";
  signal out_s : std_logic_vector(15 downto 0);
begin
  dut : entity work.parts
    port map (clk_i => clk_s, rst_i => rst_s, in_i => in_s, out_o => out_s, any_o => any_s);

  stimulus : process is
  begin
    for k in 1 to 400 loop
      wait for 5 ns;
      clk_s <= not clk_s;
      if k = 6 then
        rst_s <= '0';
      end if;
      if k mod 7 = 0 then
        in_s <= std_logic_vector(unsigned(in_s) + 771);
      end if;
      if k mod 4 = 0 then
        report "out " & integer'image(to_integer(unsigned(out_s))) & " any " & std_logic'image(any_s);
      end if;
    end loop;
    wait;
  end process stimulus;
end architecture sim;
